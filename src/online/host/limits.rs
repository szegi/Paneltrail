//! What a source may use up. It is a program of somebody else, and one that runs without end or
//! takes all memory must not take Paneltrail with it.

use std::ptr::NonNull;
use std::sync::Arc;
use wasmer::sys::vm::{
    MemoryError, MemoryStyle, TableStyle, VMMemory, VMMemoryDefinition, VMTable, VMTableDefinition,
};
use wasmer::sys::{
    BaseTunables, CompilerConfig, Cranelift, EngineBuilder, NativeEngineExt, Target, Tunables,
};
use wasmer::{AsStoreMut, Engine, Instance, MemoryType, Pages, Store, TableType};
use wasmer_middlewares::Metering;
use wasmer_middlewares::metering::{MeteringPoints, get_remaining_points, set_remaining_points};

/// Steps one call may take. Reading the longest list of chapters takes a few hundred million;
/// this many take some ten seconds.
const MOST_STEPS: u64 = 20_000_000_000;
/// The most memory of one source: 512 MiB.
const MOST_MEMORY: Pages = Pages(512 * 16);

/// Where a source runs, with those limits.
pub fn store() -> Store {
    let mut compiler = Cranelift::default();
    compiler.push_middleware(Arc::new(Metering::new(MOST_STEPS, |_| 1)));
    let mut engine: Engine = EngineBuilder::new(compiler).engine().into();
    engine.set_tunables(Limited(BaseTunables::for_target(&Target::default())));
    Store::new(engine)
}

/// To be called before each call, which may take all steps again.
pub fn allow_work(store: &mut impl AsStoreMut, instance: &Instance) {
    set_remaining_points(store, instance, MOST_STEPS);
}

/// Whether the last call was stopped because it took too many steps.
pub fn is_used_up(store: &mut impl AsStoreMut, instance: &Instance) -> bool {
    get_remaining_points(store, instance) == MeteringPoints::Exhausted
}

/// The usual ways of wasmer, with an end to how far memory grows.
struct Limited(BaseTunables);

fn limited(memory: &MemoryType) -> MemoryType {
    let most = memory
        .maximum
        .map_or(MOST_MEMORY, |own| own.min(MOST_MEMORY));
    MemoryType {
        maximum: Some(most),
        ..*memory
    }
}

fn check(memory: &MemoryType) -> Result<MemoryType, MemoryError> {
    if memory.minimum > MOST_MEMORY {
        return Err(MemoryError::Generic("It asks for too much memory".into()));
    }
    Ok(limited(memory))
}

impl Tunables for Limited {
    fn memory_style(&self, memory: &MemoryType) -> MemoryStyle {
        self.0.memory_style(&limited(memory))
    }

    fn table_style(&self, table: &TableType) -> TableStyle {
        self.0.table_style(table)
    }

    fn create_host_memory(
        &self,
        ty: &MemoryType,
        style: &MemoryStyle,
    ) -> Result<VMMemory, MemoryError> {
        self.0.create_host_memory(&check(ty)?, style)
    }

    unsafe fn create_vm_memory(
        &self,
        ty: &MemoryType,
        style: &MemoryStyle,
        place: NonNull<VMMemoryDefinition>,
    ) -> Result<VMMemory, MemoryError> {
        // SAFETY: the caller answers for `place`, which is only passed on.
        unsafe { self.0.create_vm_memory(&check(ty)?, style, place) }
    }

    fn create_host_table(&self, ty: &TableType, style: &TableStyle) -> Result<VMTable, String> {
        self.0.create_host_table(ty, style)
    }

    unsafe fn create_vm_table(
        &self,
        ty: &TableType,
        style: &TableStyle,
        place: NonNull<VMTableDefinition>,
    ) -> Result<VMTable, String> {
        // SAFETY: the caller answers for `place`, which is only passed on.
        unsafe { self.0.create_vm_table(ty, style, place) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmer::{Module, imports};

    fn run(program: &str) -> (Store, Instance) {
        let mut store = store();
        let module = Module::new(&store, program).unwrap();
        let instance = Instance::new(&mut store, &module, &imports! {}).unwrap();
        (store, instance)
    }

    #[test]
    fn a_source_that_never_ends_is_stopped() {
        let (mut store, instance) =
            run(r#"(module (func (export "spin") (loop br 0)) (func (export "rest")))"#);
        let spin = instance.exports.get_function("spin").unwrap();
        // Fewer steps than a real call gets, so that the test is short.
        set_remaining_points(&mut store, &instance, 1_000_000);
        assert!(spin.call(&mut store, &[]).is_err());
        assert!(is_used_up(&mut store, &instance));
        allow_work(&mut store, &instance);
        let rest = instance.exports.get_function("rest").unwrap();
        assert!(rest.call(&mut store, &[]).is_ok());
        assert!(!is_used_up(&mut store, &instance));
    }

    #[test]
    fn memory_grows_only_so_far() {
        let (mut store, instance) = run(r#"(module (memory (export "memory") 1)
                (func (export "grow") (param i32) (result i32) local.get 0 memory.grow))"#);
        let grow = instance.exports.get_function("grow").unwrap();
        let mut by = |pages: i32| {
            let was = grow.call(&mut store, &[wasmer::Value::I32(pages)]).unwrap();
            was[0].unwrap_i32()
        };
        assert_eq!(by(16), 1);
        assert_eq!(by(512 * 16), -1);
        assert_eq!(by(16), 17);
    }
}
