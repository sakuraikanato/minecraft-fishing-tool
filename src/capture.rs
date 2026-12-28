use crate::{input::Target, ocr::Ocr};
use minecraft_fishing_tool::subtitle::{Image, Region};
use std::{
    sync::{Arc, Condvar, Mutex, OnceLock},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
        System::{
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            WinRT::{
                Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop,
                RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
            },
        },
    },
    core::{Error, Interface, Result as WinResult, factory},
};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::{
        Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::ClientToScreen,
    },
};

#[cfg(test)]
thread_local! {pub static TEST_TIME: std::cell::Cell<Option<u64>>=const{std::cell::Cell::new(None)};}
pub fn now() -> u64 {
    #[cfg(test)]
    if let Some(t) = TEST_TIME.get() {
        return t;
    }
    static FREQ: OnceLock<i64> = OnceLock::new();
    let f = *FREQ.get_or_init(|| unsafe {
        let mut n = 0;
        QueryPerformanceFrequency(&mut n).unwrap();
        n
    });
    let mut n = 0;
    unsafe { QueryPerformanceCounter(&mut n).unwrap() };
    (n as u128 * 1000 / f as u128) as u64
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

struct Camera {
    size: SizeInt32,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    staging: [Option<(u32, u32, ID3D11Texture2D)>; 2],
    last_preview: u64,
    _apt: Apartment,
}
impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
impl Camera {
    fn open(target: &Target) -> WinResult<Self> {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
            let apt = Apartment;
            let access = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = access.CreateForWindow(HWND(target.handle()))?;
            let size = item.Size()?;
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.ok_or_else(Error::empty)?;
            let context = context.ok_or_else(Error::empty)?;
            let dxgi: IDXGIDevice = device.cast()?;
            let d3d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &d3d,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                size,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            session.StartCapture()?;
            Ok(Self {
                device,
                context,
                pool,
                session,
                size,
                staging: [None, None],
                last_preview: 0,
                _apt: apt,
            })
        }
    }

    fn copy(
        &mut self,
        src: &ID3D11Texture2D,
        [left, top, right, bottom]: [u32; 4],
        thumbnail: bool,
    ) -> WinResult<Image> {
        let w = right - left;
        let h = bottom - top;
        unsafe {
            let stage = &mut self.staging[usize::from(thumbnail)];
            if !matches!(stage,Some((x,y,_)) if *x==w && *y==h) {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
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
                let mut t = None;
                self.device.CreateTexture2D(&desc, None, Some(&mut t))?;
                *stage = Some((w, h, t.ok_or_else(Error::empty)?));
            }
            let dst = &stage.as_ref().unwrap().2;
            let area = D3D11_BOX {
                left,
                top,
                front: 0,
                right,
                bottom,
                back: 1,
            };
            self.context
                .CopySubresourceRegion(dst, 0, 0, 0, 0, src, 0, Some(&area));
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(dst, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let step = if thumbnail {
                (w / 640).max(h / 400).max(1)
            } else {
                1
            };
            let mut pixels = Vec::with_capacity((w.div_ceil(step) * h.div_ceil(step) * 4) as usize);
            // The mapped staging texture is read-only and rows may have padding.
            for y in (0..h).step_by(step as usize) {
                let p = map
                    .pData
                    .cast::<u8>()
                    .add(y as usize * map.RowPitch as usize);
                let row = std::slice::from_raw_parts(p, (w * 4) as usize);
                if step == 1 {
                    pixels.extend_from_slice(row)
                } else {
                    for pixel in row.as_chunks::<4>().0.iter().step_by(step as usize) {
                        pixels.extend_from_slice(pixel);
                    }
                }
            }
            self.context.Unmap(dst, 0);
            Ok(Image {
                width: w.div_ceil(step) as usize,
                height: h.div_ceil(step) as usize,
                pixels,
            })
        }
    }

    fn grab(&mut self, target: &Target, config: Config) -> WinResult<Option<Frame>> {
        let Ok(mut f) = self.pool.TryGetNextFrame() else {
            return Ok(None);
        };
        if let Ok(later) = self.pool.TryGetNextFrame() {
            let _ = f.Close();
            f = later;
        }
        let at = (f.SystemRelativeTime()?.Duration / 10000) as u64;
        let size = f.ContentSize()?;
        if size.Width != self.size.Width || size.Height != self.size.Height {
            return Err(Error::new(
                windows::core::HRESULT(-1),
                "サイズ変更。対象を再選択してください。",
            ));
        }
        let surface: IDirect3DDxgiInterfaceAccess = f.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { surface.GetInterface()? };
        let (cw, ch, _) = target.size().ok_or_else(Error::empty)?;
        let fw = size.Width as u32;
        let fh = size.Height as u32;
        if fw < cw || fh < ch || fw > 16384 || fh > 16384 {
            return Err(Error::new(
                windows::core::HRESULT(-1),
                "描画範囲を取得できません。",
            ));
        }
        let mut rect = RECT::default();
        let mut origin = POINT::default();
        unsafe {
            DwmGetWindowAttribute(
                target.handle(),
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut rect as *mut RECT).cast(),
                std::mem::size_of::<RECT>() as u32,
            );
            ClientToScreen(target.handle(), &mut origin);
        }
        let x = if rect.right - rect.left == size.Width {
            (origin.x - rect.left).clamp(0, (fw - cw) as i32) as u32
        } else {
            (fw - cw) / 2
        };
        let y = if rect.bottom - rect.top == size.Height {
            (origin.y - rect.top).clamp(0, (fh - ch) as i32) as u32
        } else {
            (fh - ch).saturating_sub(x)
        };
        let [l, t, r, b] = if config.full {
            [0, 0, cw, ch]
        } else {
            config.region.pixels(cw, ch)
        };
        let image = self.copy(&texture, [x + l, y + t, x + r, y + b], false)?;
        // A debug view must not change the OCR crop, cadence or generation.
        let preview = if !config.debug || config.full {
            self.staging[1] = None;
            None
        } else if at.saturating_sub(self.last_preview) >= 125 {
            self.last_preview = at;
            self.copy(&texture, [x, y, x + cw, y + ch], true).ok()
        } else {
            None
        };
        f.Close()?;
        Ok(Some(Frame {
            at,
            generation: config.generation,
            image,
            preview,
            full: config.full,
        }))
    }
}
#[derive(Clone, Copy)]
struct Config {
    debug: bool,
    generation: u64,
    region: Region,
    full: bool,
    interval_ms: u64,
}
pub struct Frame {
    preview: Option<Image>,
    pub at: u64,
    pub generation: u64,
    pub image: Image,
    pub full: bool,
}
pub struct Reading {
    pub frame: Frame,
    pub words: Vec<String>,
}
impl Reading {
    fn from_frame(engine: &mut Ocr, frame: Frame) -> Result<Self, String> {
        let words = if frame.full {
            Vec::new()
        } else {
            engine.read(&frame.image, frame.generation, frame.at)?
        };
        Ok(Self { frame, words })
    }
}
struct Pipeline {
    preview: Option<Image>,
    config: Config,
    running: bool,
    pending: Option<Frame>,
    newest: Option<Reading>,
    error: Option<String>,
    last: u64,
}
type Shared = Arc<(Mutex<Pipeline>, Condvar)>;
fn launch(
    shared: &Shared,
    task: impl FnOnce(&Shared) -> Result<(), String> + Send + 'static,
) -> JoinHandle<()> {
    let pipe = shared.clone();
    thread::spawn(move || {
        if let Err(err) = task(&pipe) {
            let mut p = pipe.0.lock().unwrap();
            p.error = Some(err);
            p.running = false;
            pipe.1.notify_all();
        }
    })
}
pub struct Monitor {
    shared: Shared,
    workers: Vec<JoinHandle<()>>,
}
impl Monitor {
    #[cfg(test)]
    pub fn interval_ms(&self) -> u64 {
        self.shared.0.lock().unwrap().config.interval_ms
    }
    #[cfg(test)]
    pub fn fixture() -> Self {
        let state = Pipeline {
            preview: None,
            config: Config {
                debug: false,
                generation: 0,
                region: Region::default(),
                full: false,
                interval_ms: 50,
            },
            running: true,
            pending: None,
            newest: None,
            error: None,
            last: 0,
        };
        Self {
            shared: Arc::new((Mutex::new(state), Condvar::new())),
            workers: vec![],
        }
    }
    #[cfg(test)]
    pub fn inject(&self, engine: &mut Ocr, image: Image, age: u64) {
        let mut p = self.shared.0.lock().unwrap();
        let generation = p.config.generation;
        let at = now().saturating_sub(age);
        p.last = at;
        let frame = Frame {
            preview: None,
            at,
            generation,
            image,
            full: p.config.full,
        };
        p.newest = Some(Reading::from_frame(engine, frame).unwrap());
    }
    pub fn open(target: Target, region: Region, interval_ms: u64) -> Self {
        let shared = Arc::new((
            Mutex::new(Pipeline {
                preview: None,
                config: Config {
                    debug: false,
                    generation: 0,
                    region,
                    full: false,
                    interval_ms,
                },
                running: true,
                pending: None,
                newest: None,
                error: None,
                last: 0,
            }),
            Condvar::new(),
        ));
        let capture = launch(&shared, move |pipe| {
            let mut cam =
                Camera::open(&target).map_err(|e| format!("映像取得に失敗しました。{e}"))?;
            loop {
                let cfg = {
                    let p = pipe.0.lock().unwrap();
                    if !p.running {
                        break;
                    }
                    p.config
                };
                if let Some(mut frame) = cam
                    .grab(&target, cfg)
                    .map_err(|e| format!("映像停止 ・ {e}"))?
                {
                    let mut p = pipe.0.lock().unwrap();
                    if p.config.generation == frame.generation && frame.at > p.last {
                        if p.config.debug
                            && let Some(img) = frame.preview.take()
                        {
                            p.preview = Some(img);
                        }
                        p.last = frame.at;
                        p.pending = Some(frame);
                        pipe.1.notify_one();
                    }
                }
                // Region selection needs a live picture so the user can cast
                // after opening it. Limit full-window readback to eight FPS.
                let interval = if cfg.full { 125 } else { cfg.interval_ms };
                thread::sleep(Duration::from_millis(interval));
            }
            Ok(())
        });
        let ocr = launch(&shared, |pipe| {
            let mut engine = Ocr::new()?;
            loop {
                let frame = {
                    let p = pipe.0.lock().unwrap();
                    let mut p = pipe
                        .1
                        .wait_while(p, |p| p.running && p.pending.is_none())
                        .unwrap();
                    if !p.running {
                        break;
                    }
                    p.pending.take().unwrap()
                };
                let reading = Reading::from_frame(&mut engine, frame)?;
                let mut p = pipe.0.lock().unwrap();
                if reading.frame.generation == p.config.generation {
                    p.newest = Some(reading)
                }
            }
            Ok(())
        });
        Self {
            shared,
            workers: vec![capture, ocr],
        }
    }
    pub fn debug_preview(&self, enabled: bool) -> Option<Image> {
        let mut p = self.shared.0.lock().unwrap();
        p.config.debug = enabled;
        p.preview.take()
    }
    pub fn configure(&self, region: Region, full: bool, interval_ms: u64) -> u64 {
        let mut p = self.shared.0.lock().unwrap();
        let generation = p.config.generation + 1;
        p.config = Config {
            debug: p.config.debug,
            generation,
            region,
            full,
            interval_ms,
        };
        p.pending = None;
        p.newest = None;
        generation
    }
    pub fn last_frame(&self) -> u64 {
        self.shared.0.lock().unwrap().last
    }
    pub fn take(&self) -> Result<Option<Reading>, String> {
        let mut p = self.shared.0.lock().unwrap();
        if let Some(s) = p.error.take() {
            return Err(s);
        }
        if self.workers.iter().any(|w| w.is_finished()) {
            return Err("映像またはOCR処理が終了しました。".into());
        }
        Ok(p.newest.take())
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        {
            let mut p = self.shared.0.lock().unwrap();
            p.running = false;
            p.pending = None;
        }
        self.shared.1.notify_all();
        for j in self.workers.drain(..) {
            let _ = j.join();
        }
    }
}
