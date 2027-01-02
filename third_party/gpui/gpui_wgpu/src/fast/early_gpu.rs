use std::{cell::Cell, sync::Arc, thread::JoinHandle};

use gpui_util::ResultExt;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::wgpu_context::MadeDevice;
use crate::wgpu_renderer::create_surface;
use crate::{CompositorGpuHint, WgpuContext, WgpuSurfaceConfig};

thread_local! {
    static LOADED: Cell<usize> = const { Cell::new(0) };
}

pub fn driver_loads_on_this_thread() -> usize {
    LOADED.get()
}

pub(crate) fn count_driver_load() {
    LOADED.set(LOADED.get() + 1);
}

pub fn outranks_opengl(kind: wgpu::DeviceType) -> bool {
    matches!(
        kind,
        wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu
    )
}

pub struct EarlyGpu(Option<JoinHandle<LoadedGpu>>);

impl EarlyGpu {
    pub fn start(
        compositor_gpu: Option<CompositorGpuHint>,
        accepts: fn(wgpu::DeviceType) -> bool,
    ) -> Option<Self> {
        std::thread::Builder::new()
            .name("EarlyGpu".into())
            .spawn(move || LoadedGpu::load(compositor_gpu, accepts))
            .inspect_err(|error| log::warn!("the first window loads the GPU driver: {error}"))
            .ok()
            .map(|worker| Self(Some(worker)))
    }

    pub(crate) fn wait(mut self) -> Option<LoadedGpu> {
        self.join()
    }

    fn join(&mut self) -> Option<LoadedGpu> {
        self.0
            .take()?
            .join()
            .inspect_err(|_| log::error!("the early GPU thread panicked"))
            .ok()
    }
}

impl Drop for EarlyGpu {
    fn drop(&mut self) {
        self.join();
    }
}

pub(crate) struct LoadedGpu {
    instance: wgpu::Instance,
    gpu: Option<(wgpu::Adapter, MadeDevice)>,
}

impl LoadedGpu {
    fn load(
        compositor_gpu: Option<CompositorGpuHint>,
        accepts: fn(wgpu::DeviceType) -> bool,
    ) -> Self {
        let instance = WgpuContext::instance_with(wgpu::Backends::VULKAN, None);
        let mut adapters = gpui::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
        WgpuContext::sort_adapters(
            &mut adapters,
            WgpuContext::device_id_filter(),
            compositor_gpu.as_ref(),
        );
        let gpu = adapters
            .into_iter()
            .next()
            .filter(|adapter| accepts(adapter.get_info().device_type))
            .and_then(|adapter| {
                let made = gpui::block_on(WgpuContext::create_device(&adapter)).log_err()?;
                Some((adapter, made))
            });
        Self { instance, gpu }
    }

    pub(crate) fn open<W>(
        &mut self,
        window: &W,
        config: &WgpuSurfaceConfig,
        is_x11: bool,
    ) -> Option<(wgpu::Surface<'static>, WgpuContext)>
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Send + Sync + Clone + 'static,
    {
        let (adapter, made) = self.gpu.take()?;
        self.try_open(adapter, made, window, config, is_x11)
            .inspect_err(|error| {
                log::info!("the early GPU can't draw this window, so all are tried: {error:#}")
            })
            .ok()
    }

    fn try_open<W>(
        &self,
        adapter: wgpu::Adapter,
        made: MadeDevice,
        window: &W,
        config: &WgpuSurfaceConfig,
        is_x11: bool,
    ) -> anyhow::Result<(wgpu::Surface<'static>, WgpuContext)>
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Send + Sync + Clone + 'static,
    {
        let display = window.display_handle()?.as_raw();
        let window_handle = window.window_handle()?.as_raw();
        let surface = create_surface(&self.instance, Some(display), window_handle)?;
        let (device, queue, dual_source_blending, color_texture_format, _) = gpui::block_on(
            WgpuContext::try_device_with_surface(&adapter, made, &surface, config, is_x11),
        )?;
        let mut context = WgpuContext::from_native_adapter_and_device(
            self.instance.clone(),
            adapter,
            device,
            queue,
            dual_source_blending,
            color_texture_format,
        );
        context.display = Some(Arc::new(window.clone()));
        Ok((surface, context))
    }
}
