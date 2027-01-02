use std::{cell::Cell, sync::Arc};

use anyhow::{Context as _, Result};
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_DEPTH_WRITE_MASK_ALL, D3D11_DEPTH_WRITE_MASK_ZERO, ID3D11BlendState,
    ID3D11DepthStencilState, ID3D11Device, ID3D11PixelShader, ID3D11VertexShader,
};

use crate::directx_renderer::{
    create_blend_state, create_blend_state_for_subpixel_rendering, create_depth_stencil_state,
    create_erase_blend_state, create_fragment_shader, create_opaque_blend_state,
    create_vertex_shader,
    shader_resources::{RawShaderBytes, ShaderModule, ShaderTarget},
};

thread_local! {
    static BUILT: Cell<usize> = const { Cell::new(0) };
}

#[derive(Clone, Default)]
pub(crate) struct PipelineCache(Arc<Mutex<Option<SharedPipelines>>>);

impl PipelineCache {
    pub(crate) fn get(&self, device: &ID3D11Device) -> Result<SharedPipelines> {
        let mut shared = self.0.lock();
        if let Some(shared) = shared.as_ref() {
            return Ok(shared.clone());
        }
        BUILT.set(BUILT.get() + 1);
        Ok(shared.insert(SharedPipelines::new(device)?).clone())
    }
}

#[derive(Clone)]
pub(crate) struct PipelineObjects {
    pub(crate) vertex: ID3D11VertexShader,
    pub(crate) fragment: ID3D11PixelShader,
    pub(crate) blend_state: ID3D11BlendState,
    pub(crate) depth_stencil_state: ID3D11DepthStencilState,
}

impl PipelineObjects {
    fn new(
        device: &ID3D11Device,
        module: ShaderModule,
        blend_state: ID3D11BlendState,
        depth_stencil_state: ID3D11DepthStencilState,
    ) -> Result<Self> {
        let vertex = RawShaderBytes::new(module, ShaderTarget::Vertex)?;
        let fragment = RawShaderBytes::new(module, ShaderTarget::Fragment)?;
        Ok(Self {
            vertex: create_vertex_shader(device, vertex.as_bytes())?,
            fragment: create_fragment_shader(device, fragment.as_bytes())?,
            blend_state,
            depth_stencil_state,
        })
    }
}

#[derive(Clone)]
pub(crate) struct SharedPipelines {
    pub(crate) shadow: PipelineObjects,
    pub(crate) quad: PipelineObjects,
    pub(crate) opaque_quad: PipelineObjects,
    pub(crate) frame_blur: PipelineObjects,
    pub(crate) path_tile: PipelineObjects,
    pub(crate) underline: PipelineObjects,
    pub(crate) mono_sprite: PipelineObjects,
    pub(crate) subpixel_sprite: PipelineObjects,
    pub(crate) poly_sprite: PipelineObjects,
    pub(crate) native_view_erase: PipelineObjects,
}

impl SharedPipelines {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let blend = create_blend_state(device)?;
        let no_depth = create_depth_stencil_state(device, D3D11_DEPTH_WRITE_MASK_ZERO)?;
        let made = |module, blend_state: &ID3D11BlendState, depth: &ID3D11DepthStencilState| {
            PipelineObjects::new(device, module, blend_state.clone(), depth.clone())
                .with_context(|| format!("Creating the {module:?} shaders"))
        };
        let blended = |module| made(module, &blend, &no_depth);
        Ok(Self {
            shadow: blended(ShaderModule::Shadow)?,
            quad: blended(ShaderModule::Quad)?,
            opaque_quad: made(
                ShaderModule::OpaqueQuad,
                &create_opaque_blend_state(device)?,
                &create_depth_stencil_state(device, D3D11_DEPTH_WRITE_MASK_ALL)?,
            )?,
            frame_blur: blended(ShaderModule::FrameBlur)?,
            path_tile: blended(ShaderModule::PathTile)?,
            underline: blended(ShaderModule::Underline)?,
            mono_sprite: blended(ShaderModule::MonochromeSprite)?,
            subpixel_sprite: made(
                ShaderModule::SubpixelSprite,
                &create_blend_state_for_subpixel_rendering(device)?,
                &no_depth,
            )?,
            poly_sprite: blended(ShaderModule::PolychromeSprite)?,
            native_view_erase: made(
                ShaderModule::NativeView,
                &create_erase_blend_state(device)?,
                &no_depth,
            )?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::BUILT;
    use crate::{DirectXDevices, directx_renderer::DirectXRenderPipelines};

    #[test]
    fn windows_share_the_pipelines_that_were_built_with_the_device() {
        let devices = std::thread::spawn(DirectXDevices::new)
            .join()
            .unwrap()
            .unwrap();
        let window = |devices: &DirectXDevices| {
            DirectXRenderPipelines::new(&devices.device, &devices.fast_pipelines).unwrap()
        };
        let (first, second) = (window(&devices), window(&devices.clone()));
        assert_eq!(
            BUILT.get(),
            0,
            "a window builds no shaders on its own thread"
        );
        assert_eq!(first.quad_pipeline.vertex, second.quad_pipeline.vertex);
        assert_eq!(first.mono_sprites.fragment, second.mono_sprites.fragment);
        assert_ne!(
            first.quad_pipeline.instances.buffer,
            second.quad_pipeline.instances.buffer
        );

        let replacement = DirectXDevices::new().unwrap();
        let moved = window(&replacement);
        assert_ne!(first.quad_pipeline.vertex, moved.quad_pipeline.vertex);
    }

    #[test]
    fn a_window_builds_the_pipelines_that_are_still_missing() {
        let mut devices = DirectXDevices::new().unwrap();
        devices.fast_pipelines = Default::default();
        let before = BUILT.get();
        for _ in 0..2 {
            DirectXRenderPipelines::new(&devices.device, &devices.fast_pipelines).unwrap();
        }
        assert_eq!(BUILT.get(), before + 1);
    }
}
