include!("capacity_probe.rs");

#[global_allocator]
static ALLOCATOR: Tracing = Tracing;
