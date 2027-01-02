// Based on the test runner of aidoku-rs (MIT, see LICENSE-aidoku-rs), changed for Paneltrail.
use super::{Ptr, WasmEnv};
use wasmer::FunctionEnvMut;

pub fn abort(mut env: FunctionEnvMut<WasmEnv>) {
    env.data_mut().write_stdout("error: abort called.\n");
}

pub fn print(mut env: FunctionEnvMut<WasmEnv>, ptr: Ptr, len: u32) {
    let Ok(str) = env.data().read_string(&env, ptr, len) else {
        env.data_mut()
            .write_stdout("error: failed to read string for printing.\n");
        return;
    };
    env.data_mut().write_stdout(&str);
    env.data_mut().write_stdout("\n");
}

/// The longest a source may sleep at once.
const LONGEST_SLEEP: i32 = 30;

pub fn sleep(_env: FunctionEnvMut<WasmEnv>, seconds: i32) {
    let seconds = seconds.clamp(0, LONGEST_SLEEP);
    std::thread::sleep(std::time::Duration::from_secs(seconds as u64));
}

pub fn send_partial_result(_env: FunctionEnvMut<WasmEnv>, _value: i32) {
    // leaving this function unimplemented for now since the test runner doesn't use partial results
}
