use carrot_fmt::{Options, format_source};

#[test]
fn c_forms_format_with_comments_and_reach_a_fixed_point() {
    let source = r#"priv c{fn abs(x:i32):i32
// wait may block
priv blocking unsafe fn wait(x:i32)}
c blocking fn read(x:CPtr<CChar>):i32
c priv unsafe fn square(x:i32):i32{x*x}
type Callback=c fn(i32,...):i32
type Alias=c
fn c(c:Callback){let values=List<c fn(i32):i32>.new()}
"#;
    let formatted = format_source(source, &Options::default()).unwrap();
    assert!(formatted.contains("priv c {"), "{formatted}");
    assert!(formatted.contains("c blocking fn read(x: CPtr<CChar>): i32"), "{formatted}");
    assert!(formatted.contains("c priv unsafe fn square(x: i32): i32"), "{formatted}");
    assert!(formatted.contains("type Callback = c fn(i32, ...): i32"), "{formatted}");
    assert!(formatted.contains("type Alias = c\nfn c"), "{formatted}");
    assert!(formatted.contains("// wait may block"), "{formatted}");
    assert!(!formatted.contains("extern"), "{formatted}");
    assert_eq!(format_source(&formatted, &Options::default()).unwrap(), formatted);
}

#[test]
fn formatter_refuses_old_c_abi_syntax() {
    assert!(format_source("extern \"C\" { fn f() }", &Options::default()).is_err());
}

#[test]
fn multiline_c_variadics_have_no_comma_after_the_ellipsis() {
    let source = r#"c fn call(one_with_a_long_name: SomePotentiallyLongType, two_with_another_long_name: SomePotentiallyLongType, three: SomePotentiallyLongType, ...): i32
 type Callback = c fn(SomePotentiallyLongType, SomePotentiallyLongType, SomePotentiallyLongType, SomePotentiallyLongType, SomePotentiallyLongType, ...): i32
"#;
    let formatted = format_source(source, &Options::default()).unwrap();
    assert_eq!(formatted.matches("\n    ...\n").count(), 2, "{formatted}");
    assert_eq!(format_source(&formatted, &Options::default()).unwrap(), formatted);
}
