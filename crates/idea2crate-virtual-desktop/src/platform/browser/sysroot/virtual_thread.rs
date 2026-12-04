use crate::arch::wasm32::{memory_atomic_notify, memory_atomic_wait32};
use crate::ffi::CStr;
use crate::io;
use crate::num::NonZero;
use crate::sync::Arc;
use crate::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use crate::thread::ThreadInit;

const WASM_PAGE: usize = 64 * 1024;
pub const DEFAULT_MIN_STACK_SIZE: usize = 2 * 1024 * 1024;

#[link(wasm_import_module = "./i2app-threads.mjs")]
unsafe extern "C" {
    fn i2app_spawn_thread_v1(task: *mut u8, stack_size: usize) -> i32;
    fn i2app_thread_can_block_v1() -> i32;
    fn i2app_thread_parallelism_v1() -> usize;
}

struct Work {
    published: AtomicBool,
    init: Option<Box<ThreadInit>>,
    finished: Arc<AtomicI32>,
}

pub struct Thread(Arc<AtomicI32>);

impl Thread {
    pub unsafe fn new(stack: usize, init: Box<ThreadInit>) -> io::Result<Self> {
        let stack = stack
            .max(WASM_PAGE)
            .checked_next_multiple_of(WASM_PAGE)
            .filter(|size| *size <= i32::MAX as usize)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let finished = Arc::new(AtomicI32::new(0));
        let task = Box::new(Work {
            published: AtomicBool::new(false),
            init: Some(init),
            finished: finished.clone(),
        });
        task.published.store(true, Ordering::Release);
        let task = Box::into_raw(task);
        // A successful request transfers the allocation to a Worker. A rejected
        // request never publishes the address, so this thread still owns it.
        if unsafe { i2app_spawn_thread_v1(task.cast(), stack) } != 0 {
            drop(unsafe { Box::from_raw(task) });
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        Ok(Self(finished))
    }

    pub fn is_finished(&self) -> bool {
        self.0.load(Ordering::Acquire) != 0
    }

    pub fn can_block() -> bool {
        unsafe { i2app_thread_can_block_v1() != 0 }
    }

    pub fn join(self) {
        while !self.is_finished() {
            assert!(
                Self::can_block(),
                "Web UI threads cannot wait for join; check is_finished first"
            );
            // A completion between the check and the wait makes this return immediately.
            unsafe { memory_atomic_wait32(self.0.as_ptr(), 0, -1) };
        }
    }
}

// This is entered once from the new instance, after wasm-bindgen initializes
// its stack and TLS against the same shared memory as the spawning thread.
#[unsafe(no_mangle)]
unsafe extern "C" fn i2app_run_thread_v1(task: *mut Work) {
    // The JS message carries the address. Synchronize access to its Rust data
    // using a Wasm atomic on the shared allocation.
    assert!(unsafe { (*task).published.load(Ordering::Acquire) });
    let mut task = unsafe { Box::from_raw(task) };
    // ThreadInit sets the current thread before the task allocation is freed.
    let run = task.init.take().unwrap().init();
    let Work { finished, .. } = *task;
    run();
    unsafe { crate::sys::thread_local::destructors::run() };
    crate::rt::thread_cleanup();
    finished.store(1, Ordering::Release);
    unsafe { memory_atomic_notify(finished.as_ptr(), u32::MAX) };
}

pub fn available_parallelism() -> io::Result<NonZero<usize>> {
    NonZero::new(unsafe { i2app_thread_parallelism_v1() }).ok_or(io::Error::UNKNOWN_THREAD_COUNT)
}

pub fn current_os_id() -> Option<u64> {
    None
}

pub fn yield_now() {}

pub fn set_name(_: &CStr) {}
