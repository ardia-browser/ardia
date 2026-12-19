use super::*;

impl Manager {
    pub fn enable(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let _serial = self.lifecycle.lock();
        self.enable_locked(id)
    }

    pub(super) fn enable_locked(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let started = self.start_locked(id);
        if let Err(problem) = &started
            && !self.closing()
        {
            if self.wants_to_run(id)
                && let Some(entry) = self.plugins.lock().get_mut(id)
            {
                entry.failure = Some(problem.clone());
            }
            self.refresh_hot();
        }
        started
    }

    pub(super) fn start_locked(self: &Arc<Self>, id: &str) -> Result<(), String> {
        if self.closing() {
            return Err(CLOSING.into());
        }
        if self.refuses_in_safe_mode() {
            return Err(super::super::safe_mode::SAFE_MODE_ON.into());
        }
        if self.is_running(id) {
            return Ok(());
        }
        let started = Instant::now();
        let (dir, source, manifest) = {
            let plugins = self.plugins.lock();
            let entry = plugins
                .get(id)
                .ok_or_else(|| format!("there's no plugin {id}"))?;
            let manifest = entry
                .found
                .manifest
                .clone()
                .map_err(|problems| problems.join("; "))?;
            (entry.found.dir.clone(), entry.found.source, manifest)
        };
        let (manifest, launch_pin) = self.runtime_manifest(id, &dir, manifest)?;
        let effective = {
            let book = self.book.lock();
            let grants = book
                .get(id)
                .ok_or("it hasn't been approved in Settings › Plugins")?;
            grants::effective(&manifest, grants)
        };
        if !effective.enabled {
            return Err("it's turned off or asks for new access".into());
        }
        self.refresh_official_approval(id, &manifest, launch_pin.is_some());
        let theme_problems = theme_files::check_themes(&dir, &manifest);
        if !theme_problems.is_empty() {
            telemetry::failed(Failure::Manifest);
            return Err(theme_problems.join("; "));
        }
        if !manifest.runs_code() {
            return self.start_declarative(id, manifest, effective, source, dir, started);
        }
        let storage_dir = host::storage::storage_dir(&self.config.data_dir, id);
        std::fs::create_dir_all(&storage_dir).map_err(|error| {
            format!("Couldn't create the plugin's storage folder. Check its permissions. {error}")
        })?;
        let ctx = PluginCtx::new(CtxParts {
            id: id.to_owned(),
            dir: dir.clone(),
            storage_dir,
            config_dir: self.config.config_dir.clone(),
            manifest: manifest.clone(),
            effective,
            isolated: self.config.isolated,
            env: Arc::clone(&self.env),
            ui: Arc::clone(&self.ui),
            theme: Arc::clone(&self.theme),
            cdp_routes: Arc::clone(&self.cdp_routes),
            journal: Arc::clone(&self.journal),
            profile_gate: Arc::clone(&self.profile_gate),
        });
        let pillars = if pillars::wanted(&manifest) {
            match Pillars::new(&ctx, &self.pillar_shared) {
                Ok(pillars) => {
                    pillars.prime();
                    let parked = Arc::clone(&pillars);
                    ctx.teardown.on_close(Box::new(move || parked.park()));
                    Some(pillars)
                }
                Err(problem) => {
                    ctx.teardown.close();
                    return Err(problem);
                }
            }
        } else {
            None
        };
        let mut modules = host::modules(&ctx, pillars.as_ref());
        modules.extend(self.programs_module(&ctx));
        let widgets = plugin_widgets(&WidgetPolicy {
            tab_viewport: effective.tab_viewport,
            webview_origins: if effective.webview_origins {
                manifest.capabilities.webview.clone()
            } else {
                Vec::new()
            },
        });
        let image_budget = Arc::clone(
            self.image_budgets
                .lock()
                .entry(id.to_owned())
                .or_insert_with(|| {
                    super::super::image_loader::PluginImageBudget::new(
                        super::super::image_loader::MAX_PLUGIN_IMAGE_DECODED_BYTES,
                    )
                }),
        );
        let mut config = RuntimeConfig::new(Arc::new(DirectorySource::new(dir.clone())))
            .widgets(Arc::new(widgets))
            .image_loader(super::super::image_loader::plugin_image_loader(
                &ctx,
                image_budget,
                Arc::clone(&self.file_image_limiter),
            ))
            .carry(crate::counted::stamp, crate::counted::deliver_stamped);
        config.thread_name = format!("ardia-plugin-{id}");
        let started_palette = self.palette.read().clone();
        if let Some(palette) = started_palette.palette.clone() {
            config = config.palette(palette);
        }
        for module in &modules {
            config = config.host_module(module.clone());
        }
        let runtime = match ShellRuntime::spawn(config) {
            Ok(runtime) => runtime,
            Err(error) => {
                ctx.teardown.close();
                telemetry::failed(Failure::Runtime);
                return Err(error.message);
            }
        };
        ctx.attach(&runtime, &modules);
        if let Some(main) = manifest.main.as_deref()
            && let Err(error) = runtime.load_while(main, LOAD_TIMEOUT, || !self.closing())
        {
            ctx.teardown.close();
            self.ui.send(UiOp::Release { owner: ctx.owner() });
            ctx.detach();
            if self.closing() {
                runtime.shutdown(Duration::ZERO);
                return Err(CLOSING.into());
            }
            runtime.shutdown(STOP_TIMEOUT);
            telemetry::failed(Failure::Entrypoint);
            return Err(format!("{main}: {}", error.message));
        }
        self.mount_contributions(&ctx, &runtime);
        let current_palette = self.palette.read();
        let mut plugins = self.plugins.lock();
        let refused = if self.closing() {
            Some(CLOSING.to_owned())
        } else if !plugins.contains_key(id) {
            Some(format!("{id} was removed while it started"))
        } else {
            None
        };
        if let Some(problem) = refused {
            drop(plugins);
            drop(current_palette);
            ctx.teardown.close();
            self.ui.send(UiOp::Release { owner: ctx.owner() });
            ctx.detach();
            runtime.shutdown(if self.closing() {
                Duration::ZERO
            } else {
                STOP_TIMEOUT
            });
            return Err(problem);
        }
        let joined = (Arc::clone(&ctx), runtime.clone());
        if let Some(entry) = plugins.get_mut(id) {
            entry.failure = None;
            entry.running = Some(Running {
                manifest: manifest.clone(),
                effective,
                live: Some(Live {
                    ctx,
                    runtime,
                    pillars: pillars.clone(),
                }),
                source,
                dir,
            });
        }
        drop(plugins);
        if current_palette.revision != started_palette.revision
            && let Some(palette) = current_palette.palette.clone()
        {
            let (ctx, runtime) = joined;
            runtime.set_palette(palette);
            let info = self.theme.read().to_json();
            ctx.emit(host::theme::MODULE, host::theme::CHANGED, &info);
        }
        drop(current_palette);
        self.env.theme_stale();
        if let Some(pillars) = &pillars {
            pillars.start();
        }
        self.refresh_hot();
        let verified_cli = id == super::super::CONTROL_PLUGIN && launch_pin.is_some();
        self.link_programs(id, launch_pin);
        if verified_cli {
            self.restore_control_after_start(&manifest);
        }
        self.finish_start(id, &manifest, started);
        Ok(())
    }

    pub(super) fn start_declarative(
        &self,
        id: &str,
        manifest: ManifestV3,
        effective: grants::Effective,
        source: Source,
        dir: PathBuf,
        started: Instant,
    ) -> Result<(), String> {
        {
            let mut plugins = self.plugins.lock();
            if self.closing() {
                return Err(CLOSING.into());
            }
            let Some(entry) = plugins.get_mut(id) else {
                return Err(format!("{id} was removed while it started"));
            };
            entry.failure = None;
            entry.running = Some(Running {
                manifest: manifest.clone(),
                effective,
                live: None,
                source,
                dir,
            });
        }
        self.refresh_hot();
        self.finish_start(id, &manifest, started);
        Ok(())
    }

    pub(super) fn finish_start(&self, id: &str, manifest: &ManifestV3, started: Instant) {
        telemetry::note(Event::Enabled);
        telemetry::took(Timing::Enable, started.elapsed());
        if let Err(problem) = self.apply_declared(id, manifest) {
            log::warn!(target: "ardia_app::plugins::v3", "{id}: {problem}");
            if let Some(entry) = self.plugins.lock().get_mut(id)
                && !entry.unsaved.contains(&problem)
            {
                entry.unsaved.push(problem);
            }
        }
        if !manifest.themes.is_empty() {
            self.remember_default();
            self.env.themes_changed();
        }
    }
}
