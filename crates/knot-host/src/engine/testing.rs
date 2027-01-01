//! Controls through which tests hold and observe running JavaScript.

use std::{collections::BTreeMap, sync::mpsc};

use parking_lot::Condvar;

use super::*;

/// Where a turn and the test holding it meet: the turn stays at [`Self::wait`]
/// until the test calls it too.
#[derive(Default)]
pub struct TestGate {
    entered: Mutex<usize>,
    ready: Condvar,
    pub timed_out: AtomicBool,
}

impl TestGate {
    pub fn wait(&self) {
        let mut entered = self.entered.lock();
        *entered += 1;
        self.ready.notify_all();
        let timeout =
            self.ready
                .wait_while_for(&mut entered, |entered| *entered < 2, Duration::from_secs(2));
        if timeout.timed_out() {
            self.timed_out.store(true, Ordering::Release);
        }
    }

    /// Waits until a turn is at the gate, without releasing it.
    pub fn wait_until_entered(&self) {
        let mut entered = self.entered.lock();
        let timeout = self.ready.wait_while_for(
            &mut entered,
            |entered| *entered == 0,
            Duration::from_secs(1),
        );
        assert!(!timeout.timed_out(), "no turn reached the gate");
    }
}

/// Initializes V8 without memory protection keys: parallel tests share the
/// process, and run JavaScript on threads that don't descend from the one that
/// happened to initialize it.
pub fn initialize_unprotected() {
    initialize(|| v8::new_unprotected_default_platform(0, false));
}

/// A pool whose turns start without a hook.
pub fn runtime_pool(config: PoolConfig) -> RuntimePool {
    initialize_unprotected();
    RuntimePool::new(config, |_| {})
}

/// A pool where every turn of `failing` panics.
pub fn runtime_pool_panicking_in(failing: ExtensionKey, config: PoolConfig) -> RuntimePool {
    initialize_unprotected();
    RuntimePool::new(config, move |key| {
        assert_ne!(key, failing, "injected extension worker panic");
    })
}

/// A graph of one module, whose URL is `specifier`.
pub fn fixture_graph(specifier: &str, source: &str) -> ModuleGraph {
    let entry = specifier.rfind('/').expect("a fixture has a file URL") + 1;
    let (root, entry) = specifier.split_at(entry);
    let files = BTreeMap::from([(entry.to_owned(), Arc::from(source))]);
    ModuleGraph::new(root, entry, files).unwrap()
}

impl RuntimePool {
    /// Loads an extension that runs no code of its own.
    pub fn load(&self, key: ExtensionKey, config: IsolateConfig) -> Result<(), RuntimePoolError> {
        let graph = fixture_graph("file:///fixtures/post-init.js", "");
        self.load_personal_config(key, config, graph)
    }

    /// Loads an extension whose only module is `source`, at the URL `specifier`.
    pub fn execute_fixture_module(
        &self,
        key: ExtensionKey,
        specifier: &str,
        source: &str,
    ) -> Result<RuntimeExecution, RuntimePoolError> {
        let graph = fixture_graph(specifier, source);
        self.load_package(key, IsolateConfig::default(), graph)
    }
}

type TestFunction = Box<dyn Fn() + Send + Sync>;

impl RuntimeCapsule {
    /// A capsule outside any pool.
    pub fn new(key: ExtensionKey, config: IsolateConfig) -> Result<Self, RuntimeError> {
        initialize_unprotected();
        let graph = fixture_graph("file:///fixtures/main.js", "");
        Self::new_with_graph(key, config, Some(&graph))
    }

    /// Runs `source` as a script on the calling thread, outside any turn, and
    /// returns its value as text. It is for inspecting the state turns leave
    /// behind: it runs no microtasks, and what it starts belongs to no root.
    pub fn eval_script(&self, source: &str) -> Result<ExecutionReport, RuntimeError> {
        const NAME: &str = "eval_script.js";
        let data = self.data.lock();
        let data = data.as_ref().ok_or_else(RuntimeError::disposed)?;
        let mut locker = data.isolate.lock();
        let scope = pin!(v8::HandleScope::new(&mut *locker));
        let mut scope = scope.init();
        let context = v8::Local::new(&scope, &data.context);
        let scope = &mut v8::ContextScope::new(&mut scope, context);
        v8::tc_scope!(let try_catch, scope);
        let source = v8::String::new(try_catch, source).unwrap();
        let value = v8::Script::compile(try_catch, source, None)
            .and_then(|script| script.run(try_catch))
            .ok_or_else(|| {
                runtime_error_from_try_catch(try_catch, RuntimeErrorKind::Exception, NAME)
            })?;
        Ok(ExecutionReport {
            value: value.to_rust_string_lossy(try_catch).into(),
            worker: std::thread::current().id(),
        })
    }

    /// Defines `__knotTestBarrier()`, which holds the calling turn at `gate`.
    pub fn install_test_barrier(&self, gate: Arc<TestGate>) {
        self.install_test_function("__knotTestBarrier", move || gate.wait());
    }

    /// Defines `__knotTestEntered()`, which reports the call on `entered`.
    pub fn install_test_entered_signal(&self, entered: mpsc::Sender<()>) {
        self.install_test_function("__knotTestEntered", move || {
            let _ = entered.send(());
        });
    }

    /// Defines the global function `name`, which runs `function` on the worker
    /// that calls it.
    fn install_test_function(&self, name: &str, function: impl Fn() + Send + Sync + 'static) {
        // V8 doesn't own what an external value points to, so the function
        // lives as long as the test process.
        let function: TestFunction = Box::new(function);
        let function: &'static TestFunction = Box::leak(Box::new(function));
        let data = self.data.lock();
        let data = data.as_ref().unwrap();
        let mut locker = data.isolate.lock();
        let scope = pin!(v8::HandleScope::new(&mut *locker));
        let mut scope = scope.init();
        let context = v8::Local::new(&scope, &data.context);
        let scope = &mut v8::ContextScope::new(&mut scope, context);
        let name = v8::String::new(scope, name).unwrap();
        let external = v8::External::new(scope, ptr::from_ref(function).cast_mut().cast());
        let function = v8::Function::builder(test_function_callback)
            .data(external.into())
            .build(scope)
            .unwrap();
        context
            .global(scope)
            .set(scope, name.into(), function.into());
    }
}

fn test_function_callback(
    _scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    arguments: v8::FunctionCallbackArguments,
    _result: v8::ReturnValue,
) {
    let function = v8::Local::<v8::External>::try_from(arguments.data()).unwrap();
    // SAFETY: `install_test_function` stored a leaked `TestFunction` here.
    let function = unsafe { &*function.value().cast::<TestFunction>() };
    function();
}
