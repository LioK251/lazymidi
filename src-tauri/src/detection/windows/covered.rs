use super::{Frame, Rect};
use ::windows::{
    core::{factory, Error, Interface, Result},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
};
use std::time::{Duration, Instant};

// Keep the window stream alive for the two readings of one step only.
pub(super) struct Capture {
    device: ID3D11Device,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    hwnd: HWND,
}
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
impl Capture {
    pub(super) fn open(handle: windows_sys::Win32::Foundation::HWND) -> Result<Self> {
        let hwnd = HWND(handle);
        unsafe {
            let item: GraphicsCaptureItem =
                factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?
                    .CreateForWindow(hwnd)?;
            let mut device = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device = device.ok_or_else(Error::empty)?;
            let dxgi: IDXGIDevice = device.cast()?;
            let winrt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &winrt,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                1,
                item.Size()?,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            let capture = Self {
                device,
                pool,
                session,
                hwnd,
            };
            capture.session.StartCapture()?;
            Ok(capture)
        }
    }

    pub(super) fn read(
        &self,
        rect: Rect,
        origin: windows_sys::Win32::Foundation::POINT,
    ) -> std::result::Result<Frame, String> {
        let deadline = Instant::now() + Duration::from_millis(400);
        loop {
            if let Ok(frame) = self.pool.TryGetNextFrame() {
                let data = unsafe { self.copy(&frame, rect, origin) };
                let _ = frame.Close();
                return Frame::new(rect, data.map_err(|_| "Roblox capture unavailable.")?);
            }
            if Instant::now() >= deadline {
                return Err("No new Roblox frame.".into());
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    unsafe fn copy(
        &self,
        frame: &::windows::Graphics::Capture::Direct3D11CaptureFrame,
        rect: Rect,
        origin: windows_sys::Win32::Foundation::POINT,
    ) -> Result<Vec<u8>> {
        let mut bounds = RECT::default();
        DwmGetWindowAttribute(
            self.hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut bounds as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )?;
        let size = frame.ContentSize()?;
        let x = origin.x - bounds.left + rect.x as i32;
        let y = origin.y - bounds.top + rect.y as i32;
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let source: ID3D11Texture2D = access.GetInterface()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        source.GetDesc(&mut desc);
        if x < 0
            || y < 0
            || x + rect.w as i32 > size.Width.min(desc.Width as i32)
            || y + rect.h as i32 > size.Height.min(desc.Height as i32)
        {
            return Err(Error::empty());
        }
        let region = D3D11_BOX {
            left: x as u32,
            top: y as u32,
            front: 0,
            right: x as u32 + rect.w as u32,
            bottom: y as u32 + rect.h as u32,
            back: 1,
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: rect.w as u32,
            Height: rect.h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut dest = None;
        self.device.CreateTexture2D(&desc, None, Some(&mut dest))?;
        let dest = dest.ok_or_else(Error::empty)?;
        let context = self.device.GetImmediateContext()?;
        context.CopySubresourceRegion(&dest, 0, 0, 0, 0, &source, 0, Some(&region));
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&dest, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let mut pixels = Vec::with_capacity(rect.w * rect.h * 4);
        for y in 0..rect.h {
            let row = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
            pixels.extend_from_slice(std::slice::from_raw_parts(row, rect.w * 4));
        }
        context.Unmap(&dest, 0);
        Ok(pixels)
    }
}
