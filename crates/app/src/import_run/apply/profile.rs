use super::*;

fn pages_of(url: &str) -> String {
    url.split('#').next().unwrap_or(url).to_owned()
}

fn favicons_for(favicons: &[ImportedFavicon], urls: &[String]) -> Vec<ImportedFavicon> {
    let wanted: HashSet<String> = urls.iter().map(|u| pages_of(u)).collect();
    favicons
        .iter()
        .filter(|f| wanted.contains(&pages_of(&f.page)))
        .cloned()
        .collect()
}

pub(super) fn favicons_later(
    later: &mut Vec<Later>,
    profile: &ProfileId,
    favicons: &[ImportedFavicon],
    urls: Vec<String>,
) {
    let icons = favicons_for(favicons, &urls);
    if icons.is_empty() || urls.is_empty() {
        return;
    }
    let profile = profile.clone();
    later.push(Later {
        kind: None,
        count_done: finish::DoneCount::None,
        profile: profile.clone(),
        bookmarks: false,
        work: Box::new(move |coordinator| {
            coordinator.import_favicons(&profile, &icons, &urls);
            Ok(landed(0))
        }),
    });
}

impl AppCoordinator {
    pub(super) fn apply_profile(
        &self,
        plan: &ImportPlan,
        cancel: &Arc<AtomicBool>,
        homes: DataHomes,
        profile: ReadProfile,
        favicons: &[ImportedFavicon],
        batch: &mut ImportBatch,
    ) {
        let DataHomes {
            destination,
            heads,
            containers,
        } = homes;
        let ImportBatch {
            tallies,
            sidebar_problems,
            groups,
            later,
            addresses_landed,
        } = batch;
        let mut data_urls: Vec<String> = Vec::new();
        if let Some(Ok(tabs)) = &profile.tabs {
            data_urls.extend(tabs.iter().map(|t| t.url.clone()));
        }
        if let Some(Ok(tabs)) = &profile.favorites {
            data_urls.extend(tabs.iter().map(|t| t.url.clone()));
        }
        if let Some(Ok(tree)) = &profile.bookmarks {
            data_urls.extend(crate::import_readers::favicon_pages(
                Some(tree),
                &[],
                &[],
                &[],
            ));
        }
        favicons_later(later, &destination, favicons, data_urls);
        let mut elsewhere: Vec<Later> = Vec::new();
        let mut defer =
            |kind: &'static str, bookmarks: bool, count_done: finish::DoneCount, work: Work| {
                later.push(Later {
                    kind: Some(kind),
                    count_done,
                    profile: destination.clone(),
                    bookmarks,
                    work,
                });
            };
        if let Some(tree) = profile.bookmarks {
            tallies.entry("bookmarks").or_default();
            match tree {
                Ok(tree) => {
                    let (into, label) = (destination.clone(), plan.source_name.clone());
                    defer(
                        "bookmarks",
                        true,
                        finish::DoneCount::Add,
                        Box::new(move |coordinator| {
                            coordinator
                                .merge_import(&into, &label, &tree)
                                .map(landed)
                                .ok_or_else(|| NOT_OPEN.to_owned())
                        }),
                    );
                }
                Err(problem) => tallies
                    .entry("bookmarks")
                    .or_default()
                    .problems
                    .push(problem),
            }
        }
        if let Some(history) = profile.history {
            tallies.entry("history").or_default();
            match history {
                Ok(entries) => {
                    let (into, stop) = (destination.clone(), Arc::clone(cancel));
                    defer(
                        "history",
                        false,
                        finish::DoneCount::Add,
                        Box::new(move |coordinator| {
                            coordinator.import_history(&into, entries, &stop)
                        }),
                    );
                }
                Err(problem) => tallies.entry("history").or_default().problems.push(problem),
            }
        }
        if let Some(passwords) = profile.passwords {
            tallies.entry("passwords").or_default();
            match passwords {
                Ok(found) => {
                    if !found.is_empty() {
                        let state = self.store.snapshot();
                        let reported = std::rc::Rc::new(std::cell::Cell::new(false));
                        let counted = std::rc::Rc::new(std::cell::Cell::new(0));
                        let mut stores = HashSet::from([state.engine_profile(&destination)]);
                        for home in &heads {
                            if !stores.insert(state.engine_profile(home)) {
                                continue;
                            }
                            let (into, stop, copy, told) = (
                                home.clone(),
                                Arc::clone(cancel),
                                found.clone(),
                                std::rc::Rc::clone(&reported),
                            );
                            elsewhere.push(Later {
                                kind: Some("passwords"),
                                count_done: finish::DoneCount::Max(std::rc::Rc::clone(&counted)),
                                profile: home.clone(),
                                bookmarks: false,
                                work: Box::new(move |coordinator| {
                                    coordinator.import_passwords(&into, copy, &stop, told)
                                }),
                            });
                        }
                        let (into, stop) = (destination.clone(), Arc::clone(cancel));
                        defer(
                            "passwords",
                            false,
                            finish::DoneCount::Max(counted),
                            Box::new(move |coordinator| {
                                coordinator.import_passwords(&into, found, &stop, reported)
                            }),
                        );
                    }
                }
                Err(problem) => tallies
                    .entry("passwords")
                    .or_default()
                    .problems
                    .push(problem),
            }
        }
        if let Some(cookies) = profile.cookies {
            tallies.entry("cookies").or_default();
            match cookies {
                Ok(found) => {
                    if !found.is_empty() {
                        let (into, stop) = (destination.clone(), Arc::clone(cancel));
                        defer(
                            "cookies",
                            false,
                            finish::DoneCount::Add,
                            Box::new(move |coordinator| {
                                coordinator.import_cookies(&into, found, &stop)
                            }),
                        );
                    }
                }
                Err(problem) => tallies.entry("cookies").or_default().problems.push(problem),
            }
        }
        for (container, found) in profile.container_cookies {
            if found.is_empty() {
                continue;
            }
            let Some(home) = containers.get(&container) else {
                tallies
                    .entry("cookies")
                    .or_default()
                    .problems
                    .push(format!("{}: {NOT_OPEN}", plural(found.len(), "cookie")));
                continue;
            };
            let (into, stop) = (home.clone(), Arc::clone(cancel));
            elsewhere.push(Later {
                kind: Some("cookies"),
                count_done: finish::DoneCount::Add,
                profile: home.clone(),
                bookmarks: false,
                work: Box::new(move |coordinator| coordinator.import_cookies(&into, found, &stop)),
            });
        }
        for (kind, found) in [
            (
                "cards",
                profile.cards.map(|r| r.map(|cards| (Vec::new(), cards))),
            ),
            ("autofill", profile.autofill),
        ] {
            let Some(found) = found else {
                continue;
            };
            tallies.entry(kind).or_default();
            match found {
                Ok((addresses, cards)) => {
                    let (into, stop, counted) = (
                        destination.clone(),
                        Arc::clone(cancel),
                        std::rc::Rc::clone(addresses_landed),
                    );
                    defer(
                        kind,
                        false,
                        finish::DoneCount::Add,
                        Box::new(move |coordinator| {
                            coordinator.import_autofill(&into, addresses, cards, &stop, counted)
                        }),
                    );
                }
                Err(problem) => tallies.entry(kind).or_default().problems.push(problem),
            }
        }
        later.append(&mut elsewhere);
        if let Some(tabs) = profile.tabs {
            tallies.entry("tabs").or_default();
            match tabs {
                Ok(tabs) if family(plan) == Family::Chromium && !profile.dia.source => {
                    self.import_chromium_windows(&destination, &tabs, &profile.tab_groups);
                }
                Ok(tabs) => self.import_tabs(&destination, &tabs),
                Err(problem) => sidebar_problems.push(problem),
            }
        }
        if let Some(favorites) = profile.favorites {
            let tally = tallies.entry("favorites").or_default();
            match favorites {
                Ok(tabs) => {
                    self.import_favorites(&destination, &tabs);
                }
                Err(problem) => tally.problems.push(problem),
            }
        }
        if let Some(list) = profile.extensions {
            let profile_name = self
                .store
                .snapshot()
                .profile(destination.as_str())
                .map(|p| p.name.clone())
                .unwrap_or_default();
            tallies.entry("extensions").or_default().done += list.len();
            groups.push(ExtensionGroup {
                profile_id: destination,
                profile_name,
                list,
            });
        }
    }
}
