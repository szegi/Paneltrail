use image::RgbaImage;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{GUID, HRESULT, Interface, PCSTR, PCWSTR, s, w};

type Make = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type MakeBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
type MakeWriter =
    unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
type MakeAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type Shutdown = unsafe extern "system" fn() -> HRESULT;

/// Of 100. Lines and lettering need more than films do.
const QUALITY: u32 = 65;

const NO_ENCODER: &str =
    "this Windows has no video encoder. Install the Media Feature Pack, or save a GIF";

fn failed(e: windows::core::Error) -> String {
    e.to_string()
}

fn library(name: PCWSTR) -> Result<HMODULE, String> {
    // SAFETY: the name is a constant, and the library is only looked for in Windows' own
    // folder.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(|_| NO_ENCODER.to_owned())
}

/// SAFETY: `F` has to be the type of the function with that name.
unsafe fn function<F: Copy>(library: HMODULE, name: PCSTR) -> Result<F, String> {
    let found = unsafe { GetProcAddress(library, name) }.ok_or(NO_ENCODER)?;
    assert_eq!(size_of::<F>(), size_of_val(&found));
    Ok(unsafe { std::mem::transmute_copy(&found) })
}

/// Calls a function that gives a new object.
fn new_object<T: Interface>(make: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T, String> {
    let mut object = std::ptr::null_mut();
    make(&mut object).ok().map_err(failed)?;
    // SAFETY: after success this is a new object of that type, which belongs to us.
    Ok(unsafe { T::from_raw(object) })
}

/// Keeps Media Foundation running on this thread.
struct Session {
    shutdown: Shutdown,
    com: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: each ends what was started in `File::create`.
        unsafe {
            let _ = (self.shutdown)();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

pub struct File {
    writer: IMFSinkWriter,
    stream: u32,
    make_sample: Make,
    make_buffer: MakeBuffer,
    bytes: u32,
    frame: i64,
    per_second: i64,
    /// Last, so that it ends after everything else is gone.
    _session: Session,
}

impl File {
    pub fn create(path: &Path, w: u32, h: u32, per_second: u32) -> Result<Self, String> {
        let platform = library(w!("mfplat.dll"))?;
        let writing = library(w!("mfreadwrite.dll"))?;
        // SAFETY: the types are those of the functions in the Windows SDK. All objects are
        // used on this thread only.
        unsafe {
            let startup: Startup = function(platform, s!("MFStartup"))?;
            let shutdown: Shutdown = function(platform, s!("MFShutdown"))?;
            let make_type: Make = function(platform, s!("MFCreateMediaType"))?;
            let make_sample: Make = function(platform, s!("MFCreateSample"))?;
            let make_buffer: MakeBuffer = function(platform, s!("MFCreateMemoryBuffer"))?;
            let make_attributes: MakeAttributes = function(platform, s!("MFCreateAttributes"))?;
            let make_writer: MakeWriter = function(writing, s!("MFCreateSinkWriterFromURL"))?;
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            if let Err(e) = startup(MF_VERSION, MFSTARTUP_LITE).ok() {
                if com {
                    CoUninitialize();
                }
                return Err(failed(e));
            }
            let session = Session { shutdown, com };

            let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            let none = std::ptr::null_mut();
            let writer: IMFSinkWriter =
                new_object(|out| make_writer(PCWSTR(name.as_ptr()), none, none, out))?;
            let pair = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
            let describe = |format: &GUID| -> Result<IMFMediaType, String> {
                let kind: IMFMediaType = new_object(|out| make_type(out))?;
                let set = || -> windows::core::Result<()> {
                    kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                    kind.SetGUID(&MF_MT_SUBTYPE, format)?;
                    kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                    kind.SetUINT64(&MF_MT_FRAME_RATE, pair(per_second, 1))?;
                    kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                    let numbers = [
                        (MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0),
                        (MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0),
                        (MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0),
                        (MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0),
                        (MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0),
                    ];
                    for (what, number) in numbers {
                        kind.SetUINT32(&what, number as u32)?;
                    }
                    Ok(())
                };
                set().map_err(failed)?;
                Ok(kind)
            };
            let output = describe(&MFVideoFormat_H264)?;
            // Only for encoders that do not know how to keep a quality.
            let bits = (w * h * per_second) as f32 * 0.3;
            let start = || -> windows::core::Result<u32> {
                output.SetUINT32(&MF_MT_AVG_BITRATE, bits as u32)?;
                output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
                writer.AddStream(&output)
            };
            let stream = start().map_err(failed)?;
            let input = describe(&MFVideoFormat_NV12)?;
            // With a fixed number of bits a second, whole pages fall apart into blocks when the
            // camera moves over them. So every frame gets what it needs.
            let wishes: IMFAttributes = new_object(|out| make_attributes(out, 3))?;
            let wish = || -> windows::core::Result<()> {
                let mode = eAVEncCommonRateControlMode_Quality.0 as u32;
                wishes.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, mode)?;
                wishes.SetUINT32(&CODECAPI_AVEncCommonQuality, QUALITY)?;
                wishes.SetUINT32(&CODECAPI_AVEncMPVGOPSize, per_second * 2)
            };
            wish().map_err(failed)?;
            writer
                .SetInputMediaType(stream, &input, &wishes)
                .or_else(|_| writer.SetInputMediaType(stream, &input, None))
                .map_err(|_| NO_ENCODER.to_owned())?;
            writer.BeginWriting().map_err(failed)?;
            Ok(Self {
                writer,
                stream,
                make_sample,
                make_buffer,
                bytes: w * h * 3 / 2,
                frame: 0,
                per_second: i64::from(per_second),
                _session: session,
            })
        }
    }

    pub fn add(&mut self, frame: &RgbaImage) -> Result<(), String> {
        let bytes = self.bytes;
        if frame.width() * frame.height() * 3 / 2 != bytes {
            return Err("a frame has another size".into());
        }
        // In units of 100 nanoseconds.
        let time = |frame: i64| frame * 10_000_000 / self.per_second;
        let (start, end) = (time(self.frame), time(self.frame + 1));
        // SAFETY: the buffer has room for `bytes`, and nobody else has it while it is
        // locked.
        unsafe {
            let buffer: IMFMediaBuffer = new_object(|out| (self.make_buffer)(bytes, out))?;
            let sample: IMFSample = new_object(|out| (self.make_sample)(out))?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None).map_err(failed)?;
            let room = std::slice::from_raw_parts_mut(data, bytes as usize);
            super::to_nv12(frame, room);
            let pass_on = || -> windows::core::Result<()> {
                buffer.Unlock()?;
                buffer.SetCurrentLength(bytes)?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(start)?;
                sample.SetSampleDuration(end - start)?;
                self.writer.WriteSample(self.stream, &sample)
            };
            pass_on().map_err(failed)?;
        }
        self.frame += 1;
        Ok(())
    }

    pub fn finish(self) -> Result<(), String> {
        // SAFETY: writing has begun, and ends here.
        unsafe { self.writer.Finalize() }.map_err(failed)
    }
}
