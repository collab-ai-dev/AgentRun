use super::*;

fn d(raw: &str) -> Option<String> {
    demangle(raw.as_bytes())
}

#[test]
fn legacy_names() {
    assert_eq!(
        d("_ZN4core3ptr13drop_in_place17h0123456789abcdefE").as_deref(),
        Some("core::ptr::drop_in_place")
    );
    // A macOS-style extra underscore, and a suffix.
    assert_eq!(
        d("__ZN3std2rt10lang_start17h0123456789abcdefE.llvm.1234").as_deref(),
        Some("std::rt::lang_start")
    );
    // A single element keeps an `h` element that is no hash.
    assert_eq!(d("_ZN3fooE").as_deref(), Some("foo"));
}

#[test]
fn legacy_trait_impls_generics_and_closures() {
    assert_eq!(
        d("_ZN70_$LT$alloc..vec..Vec$LT$T$C$A$GT$$u20$as$u20$core..ops..drop..Drop$GT$4drop17h0123456789abcdefE")
            .as_deref(),
        Some("<alloc::vec::Vec<T,A> as core::ops::drop::Drop>::drop")
    );
    assert_eq!(
        d("_ZN3app4main28_$u7b$$u7b$closure$u7d$$u7d$17h0123456789abcdefE").as_deref(),
        Some("app::main::{{closure}}")
    );
}

#[test]
fn legacy_escapes() {
    assert_eq!(
        d("_ZN3app24$RF$$BP$$LP$$RP$$u7e$x.y17h0123456789abcdefE").as_deref(),
        Some("app::&*()~x.y")
    );
}

#[test]
fn malformed_legacy_names_are_none() {
    assert_eq!(d("_ZN3fo"), None);
    assert_eq!(d("_ZN3fooEtrailing"), None);
    assert_eq!(d("_ZNE"), None);
    assert_eq!(d("_ZN3app5$XX$y17h0123456789abcdefE"), None);
    assert_eq!(d("main"), None);
    assert_eq!(display(b"main"), "main");
}

#[test]
fn v0_paths() {
    assert_eq!(d("_RNvC6_123foo3bar").as_deref(), Some("123foo::bar"));
    assert_eq!(
        d("_RNvCs1234_7mycrate4main").as_deref(),
        Some("mycrate::main")
    );
    // A suffix is dropped.
    assert_eq!(
        d("_RNvC7mycrate4main.llvm.99").as_deref(),
        Some("mycrate::main")
    );
}

#[test]
fn v0_closures_shims_and_the_instantiating_crate() {
    assert_eq!(
        d("_RNCNCNgCs6DXkGYLi8lr_2cc5spawn00B5_").as_deref(),
        Some("cc::spawn::{closure#0}::{closure#0}")
    );
    assert_eq!(d("_RNCNvC1a1fs_0").as_deref(), Some("a::f::{closure#1}"));
    assert_eq!(
        d("_RNSNvC1a1f6vtable").as_deref(),
        Some("a::f::{shim:vtable#0}")
    );
}

#[test]
fn v0_trait_and_inherent_impls() {
    assert_eq!(
        d("_RNvXC7mycrateNtC7mycrate3FooNtNtC4core3fmt5Debug3fmt").as_deref(),
        Some("<mycrate::Foo as core::fmt::Debug>::fmt")
    );
    // The same with a back reference to the crate root.
    assert_eq!(
        d("_RNvXC7mycrateNtB2_3FooNtNtC4core3fmt5Debug3fmt").as_deref(),
        Some("<mycrate::Foo as core::fmt::Debug>::fmt")
    );
    assert_eq!(
        d("_RNvMC7mycrateINtB2_3FoomE3new").as_deref(),
        Some("<mycrate::Foo<u32>>::new")
    );
    assert_eq!(
        d("_RNvYNtC1a1SNtC1a1T1f").as_deref(),
        Some("<a::S as a::T>::f")
    );
}

#[test]
fn v0_generics() {
    assert_eq!(
        d("_RINbNbCskIICzLVDPPb_5alloc5alloc8box_freeDINbNiB4_5boxed5FnBoxuEp6OutputuEL_ECs1iopQbuBiw2_3std")
            .as_deref(),
        Some("alloc::alloc::box_free::<dyn alloc::boxed::FnBox<(), Output = ()>>")
    );
    let cases = [
        ("_RINvC1a1fjE", "a::f::<usize>"),
        ("_RINvC1a1fReE", "a::f::<&str>"),
        ("_RINvC1a1fQShE", "a::f::<&mut [u8]>"),
        ("_RINvC1a1fAhj4_E", "a::f::<[u8; 4]>"),
        ("_RINvC1a1fTlbEE", "a::f::<(i32, bool)>"),
        ("_RINvC1a1fTlEE", "a::f::<(i32,)>"),
        ("_RINvC1a1fuE", "a::f::<()>"),
        ("_RINvC1a1fPhOhE", "a::f::<*const u8, *mut u8>"),
        ("_RINvC1a1fFUKCmEuE", "a::f::<unsafe extern \"C\" fn(u32)>"),
        ("_RINvC1a1fFmElE", "a::f::<fn(u32) -> i32>"),
        ("_RINvC1a1fFG_RL0_hEuE", "a::f::<for<'a> fn(&'a u8)>"),
        ("_RINvC1a1fDNtC1a1TEL_E", "a::f::<dyn a::T>"),
        ("_RINvC1a1fL_E", "a::f::<'_>"),
        ("_RINvC1a1fKj10_E", "a::f::<16>"),
        ("_RINvC1a1fKanff_E", "a::f::<-255>"),
        ("_RINvC1a1fKb1_E", "a::f::<true>"),
        ("_RINvC1a1fKc61_E", "a::f::<'a'>"),
        ("_RINvC1a1fKpE", "a::f::<_>"),
        ("_RINvC1a1fINtC1a1VmEE", "a::f::<a::V<u32>>"),
    ];
    for (raw, want) in cases {
        assert_eq!(d(raw).as_deref(), Some(want), "{raw}");
    }
}

#[test]
fn malformed_v0_names_are_none() {
    for raw in [
        "_R",
        "_RNvC1a",
        "_RNvC1a1fX",
        "_RB_",
        "_RNvB0_1f",
        "_R0NvC1a1f",
        "_RINvC1a1fKZ1_E",
        "_RINvC1a1fKjG_E",
    ] {
        assert_eq!(d(raw), None, "{raw}");
    }
}

#[test]
fn deep_nesting_is_bounded() {
    let raw = format!("_R{}C1a{}", "Nv".repeat(200), "1f".repeat(200));
    assert_eq!(d(&raw), None);
    let raw = format!("_R{}C1a{}", "Nv".repeat(20), "1f".repeat(20));
    assert!(d(&raw).is_some());
}
