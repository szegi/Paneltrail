// Based on the test runner of aidoku-rs (MIT, see LICENSE-aidoku-rs), changed for Paneltrail.
type Result<T> = std::result::Result<T, String>;

fn anyhow(message: &str) -> String {
    message.to_string()
}
use super::libs::{GlobalStore, UserDefaults};
use wasmer::*;

/// A standard descriptor, used for data exchange between the runner and the source (reference id).
///
/// Valid descriptors will always be positive.
pub type Rid = i32;

/// An error code, descriptor, or result value.
///
/// Error codes are negative, while descriptors are positive.
/// A zero value indicates success.
pub type FFIResult = i32;

/// A WebAssembly pointer.
pub type Ptr = u32;

#[derive(Default)]
pub struct WasmEnv {
    pub memory: Option<Memory>,
    pub store: GlobalStore,
    pub defaults: UserDefaults,
    pub stdout: String,
    /// The pace a source asked its requests to keep.
    pub rate_limit: Option<RateLimit>,
}

/// At most `permits` requests in each `period`; one more waits for the oldest to age out.
#[derive(Debug, Clone)]
pub struct RateLimit {
    pub permits: usize,
    pub period: std::time::Duration,
    pub sent: std::collections::VecDeque<std::time::Instant>,
}

impl RateLimit {
    pub fn wait_for_turn(&mut self) {
        if self.permits == 0 {
            return;
        }
        let now = std::time::Instant::now();
        while self
            .sent
            .front()
            .is_some_and(|t| now.duration_since(*t) >= self.period)
        {
            self.sent.pop_front();
        }
        if self.sent.len() >= self.permits
            && let Some(oldest) = self.sent.front()
        {
            let wait = self.period.saturating_sub(now.duration_since(*oldest));
            std::thread::sleep(wait.min(std::time::Duration::from_secs(120)));
            self.sent.pop_front();
        }
        self.sent.push_back(std::time::Instant::now());
    }
}

impl WasmEnv {
    pub fn new() -> Self {
        Self {
            memory: None,
            store: GlobalStore::new(),
            defaults: UserDefaults::new(),
            stdout: String::new(),
            rate_limit: None,
        }
    }

    pub fn read_u32(&self, store: &(impl AsStoreRef + ?Sized), ptr: Ptr) -> Result<u32> {
        let memory = self
            .memory
            .as_ref()
            .ok_or(anyhow("Memory not initialized"))?;
        let memory_view = memory.view(&store);
        let ptr: WasmPtr<u32> = WasmPtr::new(ptr);
        let value = ptr.read(&memory_view).unwrap_or(0);
        Ok(value)
    }

    pub fn read_values<T: ValueType>(
        &self,
        store: &(impl AsStoreRef + ?Sized),
        ptr: Ptr,
        len: u32,
    ) -> Result<Vec<T>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        let memory = self
            .memory
            .as_ref()
            .ok_or(anyhow("Memory not initialized"))?;
        let memory_view = memory.view(&store);

        let ptr: WasmPtr<T> = WasmPtr::new(ptr);
        let mut data = Vec::new();
        let bytes = ptr.slice(&memory_view, len).map_err(|e| e.to_string())?;
        for byte in bytes.iter() {
            data.push(byte.read().map_err(|e| e.to_string())?);
        }
        Ok(data)
    }

    pub fn read_bytes(
        &self,
        store: &(impl AsStoreRef + ?Sized),
        ptr: Ptr,
        len: u32,
    ) -> Result<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        let memory = self
            .memory
            .as_ref()
            .ok_or(anyhow("Memory not initialized"))?;
        let memory_view = memory.view(&store);

        let ptr: WasmPtr<u8> = WasmPtr::new(ptr);
        let mut data = Vec::new();
        let bytes = ptr.slice(&memory_view, len).map_err(|e| e.to_string())?;
        for byte in bytes.iter() {
            data.push(byte.read().map_err(|e| e.to_string())?);
        }
        Ok(data)
    }

    pub fn read_item_bytes(&self, store: &(impl AsStoreRef + ?Sized), ptr: Ptr) -> Result<Vec<u8>> {
        let len = self.read_u32(store, ptr)?;
        let len = len.checked_sub(8).ok_or_else(|| anyhow("Item too short"))?;
        self.read_bytes(store, ptr + 8, len)
    }

    pub fn read_string(
        &self,
        store: &(impl AsStoreRef + ?Sized),
        ptr: Ptr,
        len: u32,
    ) -> Result<String> {
        if len == 0 {
            return Ok(String::new());
        }
        let memory = self
            .memory
            .as_ref()
            .ok_or(anyhow("Memory not initialized"))?;
        let memory_view = memory.view(&store);
        let ptr: WasmPtr<u8> = WasmPtr::new(ptr);
        let str = ptr
            .read_utf8_string(&memory_view, len)
            .map_err(|e| e.to_string())?;
        Ok(str)
    }

    pub fn write_string(
        &self,
        store: &(impl AsStoreRef + ?Sized),
        ptr: Ptr,
        str: &str,
    ) -> Result<()> {
        self.write_buffer(store, ptr, str.as_bytes())
    }

    pub fn write_buffer(
        &self,
        store: &(impl AsStoreRef + ?Sized),
        ptr: Ptr,
        bytes: &[u8],
    ) -> Result<()> {
        let memory = self
            .memory
            .as_ref()
            .ok_or(anyhow("Memory not initialized"))?;
        let memory_view = memory.view(&store);
        memory_view
            .write(ptr as u64, bytes)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn write_values<T: ValueType>(
        &self,
        store: &(impl AsStoreRef + ?Sized),
        ptr: Ptr,
        values: Vec<T>,
    ) -> Result<()> {
        let memory = self
            .memory
            .as_ref()
            .ok_or(anyhow("Memory not initialized"))?;
        let memory_view = memory.view(&store);

        let ptr: WasmPtr<T> = WasmPtr::new(ptr);
        let buffer = ptr
            .slice(&memory_view, values.len() as u32)
            .map_err(|e| e.to_string())?;
        for (idx, val) in values.into_iter().enumerate() {
            buffer.write(idx as u64, val).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn write_stdout(&mut self, str: &str) {
        // Only the end is kept, for telling what went wrong.
        self.stdout.push_str(str);
        if self.stdout.len() > 16 * 1024 {
            let mut cut = self.stdout.len() - 8 * 1024;
            while !self.stdout.is_char_boundary(cut) {
                cut += 1;
            }
            self.stdout.drain(..cut);
        }
    }
}
