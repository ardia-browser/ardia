use gpui_util::ResultExt;
use windows::Win32::{
    Foundation::S_FALSE,
    Graphics::Direct3D11::{
        D3D11_QUERY_DESC, D3D11_QUERY_EVENT, ID3D11Device, ID3D11DeviceContext, ID3D11Query,
    },
};
use windows::core::Interface;

#[derive(Default)]
pub(crate) struct PresentedFrame {
    query: Option<ID3D11Query>,
    incomplete: bool,
}

impl PresentedFrame {
    pub(crate) fn presented(&mut self, device: &ID3D11Device, context: &ID3D11DeviceContext) {
        self.incomplete = false;
        if self.query.is_none() {
            let desc = D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            };
            unsafe { device.CreateQuery(&desc, Some(&mut self.query)) }.log_err();
        }
        if let Some(query) = &self.query {
            unsafe { context.End(query) };
        }
    }

    pub(crate) fn presented_in_part(&mut self) {
        self.incomplete = true;
    }

    pub(crate) fn is_drawn(&self, context: &ID3D11DeviceContext) -> bool {
        if self.incomplete {
            return false;
        }
        let Some(query) = &self.query else {
            return true;
        };
        let status = unsafe {
            (Interface::vtable(context).GetData)(
                context.as_raw(),
                query.as_raw(),
                std::ptr::null_mut(),
                0,
                0,
            )
        };
        status != S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;

    use super::PresentedFrame;
    use crate::fast::layers::tests::create_device;

    #[test]
    fn a_presented_frame_is_reported_drawn_once_the_gpu_is_done() {
        let (device, context) = create_device(D3D_DRIVER_TYPE_WARP).expect("a WARP device");
        let mut frame = PresentedFrame::default();
        assert!(frame.is_drawn(&context), "nothing was presented yet");
        for _ in 0..3 {
            frame.presented(&device, &context);
            assert!(frame.query.is_some(), "the device makes event queries");
            let limit = Instant::now() + Duration::from_secs(5);
            while !frame.is_drawn(&context) {
                assert!(Instant::now() < limit, "the GPU never finished");
                std::thread::yield_now();
            }
            frame.presented_in_part();
            assert!(
                !frame.is_drawn(&context),
                "a frame shown in part waits for the next whole one"
            );
        }
    }
}
