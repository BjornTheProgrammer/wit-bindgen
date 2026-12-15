#![allow(unused_macros, reason = "testing codegen, not functionality")]
#![allow(
    dead_code,
    unused_variables,
    reason = "testing codegen, not functionality"
)]

// These call `export!` so the native export symbols, which live inside the
// `__export_*_cabi!` macro, actually get compiled.
#[allow(unused, reason = "testing codegen, not functionality")]
mod native_symbols {
    wit_bindgen::generate!({
        inline: r#"
        package test:native;

        interface operations {
            resource thing {
                constructor(x: u32);
                get: func() -> u32;
            }
            add: func(a: u32, b: u32) -> u32;
            describe: func(value: u32) -> string;
            peek: func(t: borrow<thing>) -> u32;
            sum: func(ts: list<borrow<thing>>) -> u32;
        }

        world test {
            import operations;
            export operations;
        }
        "#,
        generate_all,
    });

    struct Component;

    impl exports::test::native::operations::Guest for Component {
        type Thing = MyThing;

        fn add(a: u32, b: u32) -> u32 {
            a + b
        }

        fn describe(value: u32) -> String {
            value.to_string()
        }

        fn peek(t: exports::test::native::operations::ThingBorrow<'_>) -> u32 {
            t.get::<MyThing>().0
        }

        fn sum(ts: Vec<exports::test::native::operations::ThingBorrow<'_>>) -> u32 {
            ts.iter().map(|t| t.get::<MyThing>().0).sum()
        }
    }

    pub struct MyThing(pub u32);

    impl exports::test::native::operations::GuestThing for MyThing {
        fn new(x: u32) -> Self {
            MyThing(x)
        }

        fn get(&self) -> u32 {
            self.0
        }
    }

    export!(Component);
}

#[allow(unused, reason = "testing codegen, not functionality")]
mod native_symbols_async {
    wit_bindgen::generate!({
        inline: r#"
        package test:native-async;

        interface operations {
            describe: async func(value: u32) -> string;
            pipe: async func(input: future<u32>, bytes: stream<u8>) -> future<string>;
        }

        world test {
            import operations;
            export operations;
        }
        "#,
        generate_all,
    });

    struct Component;

    impl exports::test::native_async::operations::Guest for Component {
        async fn describe(value: u32) -> String {
            value.to_string()
        }

        async fn pipe(
            _input: wit_bindgen::FutureReader<u32>,
            _bytes: wit_bindgen::StreamReader<u8>,
        ) -> wit_bindgen::FutureReader<String> {
            todo!()
        }
    }

    export!(Component);
}

// Import shims define no symbols, so two worlds importing the same
// interface link side by side.
#[allow(unused, reason = "testing codegen, not functionality")]
mod native_symbols_shared_one {
    wit_bindgen::generate!({
        inline: r#"
        package test:native-shared;
        interface operations { add: func(a: u32, b: u32) -> u32; }
        world one { import operations; }
        "#,
        generate_all,
    });
}

#[allow(unused, reason = "testing codegen, not functionality")]
mod native_symbols_shared_two {
    wit_bindgen::generate!({
        inline: r#"
        package test:native-shared;
        interface operations { add: func(a: u32, b: u32) -> u32; }
        world two { import operations; }
        "#,
        generate_all,
    });
}

// Binding the *same* world twice needs `type_section_suffix` for the world
// marker and `export_prefix` for the export names; drop either and it fails
// to link with a duplicate symbol.
macro_rules! native_symbols_same_world {
    ($module:ident, $tag:literal) => {
        #[allow(unused, reason = "testing codegen, not functionality")]
        mod $module {
            wit_bindgen::generate!({
                inline: r#"
                package test:native-same-world;
                world w { export run: func() -> u32; }
                "#,
                generate_all,
                type_section_suffix: $tag,
                export_prefix: $tag,
            });

            struct Component;

            impl Guest for Component {
                fn run() -> u32 {
                    0
                }
            }

            export!(Component);
        }
    };
}

native_symbols_same_world!(native_symbols_same_world_a, "a_");
native_symbols_same_world!(native_symbols_same_world_b, "b_");

#[cfg(not(target_family = "wasm"))]
#[test]
fn native_world_metadata_decodes() {
    unsafe extern "C" {
        fn __wit_bindgen_world_testX3AnativeX2Ftest(len: *mut usize) -> *const u8;
    }

    let mut len = 0usize;
    let ptr = unsafe { __wit_bindgen_world_testX3AnativeX2Ftest(&mut len) };
    assert!(!ptr.is_null());
    assert!(len > 0);
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };

    let (resolve, pkg_id) = match wit_component::decode(bytes).unwrap() {
        wit_component::DecodedWasm::WitPackage(resolve, pkg_id) => (resolve, pkg_id),
        wit_component::DecodedWasm::Component(..) => panic!("expected an encoded WIT package"),
    };
    assert_eq!(resolve.packages[pkg_id].name.to_string(), "test:native");
    let world_id = resolve.select_world(&[pkg_id], None).unwrap();
    let world = &resolve.worlds[world_id];
    assert_eq!(world.name, "test");
    assert!(!world.imports.is_empty());
    assert!(!world.exports.is_empty());
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn native_import_resolver_dispatches() {
    unsafe extern "C" fn host_add(a: i32, b: i32) -> i32 {
        a + b
    }

    unsafe {
        wit_bindgen::rt::register_import_resolver(|module, name| {
            if module == "test:native/operations" && name == "add" {
                core::ptr::NonNull::new(host_add as *mut ())
            } else {
                None
            }
        });
    }

    assert_eq!(native_symbols::test::native::operations::add(20, 22), 42);
}

// The host passes a borrow of an exported resource as its rep, a full pointer,
// whether flat or in memory.
#[cfg(not(target_family = "wasm"))]
#[test]
fn native_exported_borrow_keeps_full_rep() {
    use native_symbols::exports::test::native::operations::Thing;
    use std::sync::Mutex;

    static REPS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    unsafe extern "C" fn resource_new(rep: *mut u8) -> i32 {
        let mut reps = REPS.lock().unwrap();
        reps.push(rep.expose_provenance());
        reps.len() as i32
    }

    unsafe extern "C" fn resource_drop(_handle: i32) {}

    unsafe extern "C" {
        fn testX3AnativeX2FoperationsX23peek(t: *mut u8) -> i32;
        fn testX3AnativeX2FoperationsX23sum(ts: *mut u8, len: usize) -> i32;
    }

    unsafe {
        wit_bindgen::rt::register_import_resolver(|module, name| match (module, name) {
            ("[export]test:native/operations", "[resource-new]thing") => {
                core::ptr::NonNull::new(resource_new as *mut ())
            }
            ("[export]test:native/operations", "[resource-drop]thing") => {
                core::ptr::NonNull::new(resource_drop as *mut ())
            }
            _ => None,
        });
    }

    let a = Thing::new(native_symbols::MyThing(7));
    let b = Thing::new(native_symbols::MyThing(35));
    let reps: Vec<*mut u8> = REPS
        .lock()
        .unwrap()
        .iter()
        .map(|&rep| core::ptr::with_exposed_provenance_mut(rep))
        .collect();
    // Heap pointers sit above 4 GiB here, so a cut rep wouldn't survive.
    assert!(reps.iter().any(|rep| rep.addr() > u32::MAX as usize));

    assert_eq!(unsafe { testX3AnativeX2FoperationsX23peek(reps[0]) }, 7);
    // The export frees the list it's given, so it gets one from the allocator.
    let mut list = core::mem::ManuallyDrop::new(reps);
    list.shrink_to_fit();
    let sum = unsafe { testX3AnativeX2FoperationsX23sum(list.as_mut_ptr().cast(), list.len()) };
    assert_eq!(sum, 42);
    drop((a, b));
}

#[test]
fn native_future_vtable_uses_target_pointer_size() {
    use native_symbols_async::wit_future::FuturePayload;
    let layout = <String as FuturePayload>::VTABLE.layout;
    assert_eq!(layout.size(), 2 * core::mem::size_of::<*const u8>());
    assert_eq!(layout.align(), core::mem::align_of::<*const u8>());
}
