use carrot_fmt::{Options, format_source};

#[test]
fn c_records_and_callback_types_format_without_changing_the_program() {
    let source = r#"type Callback=extern "C" fn(i32,CPtr<CVoid>,...):i32
union Number repr(C){i:i32,f:f32}
struct Packed:Copy repr(C,packed(2)){tag:u8,value:i32}
fn main(){unsafe{let p=0 as extern "C" fn():()
let values=List<extern "C" fn(i32):i32>.new()}}
"#;
    let formatted = format_source(source, &Options::default()).unwrap();
    assert!(formatted.contains("extern \"C\" fn(i32, CPtr<CVoid>, ...): i32"));
    assert!(formatted.contains("union Number repr(C)"));
    assert!(formatted.contains("repr(C, packed(2))"));
    assert_eq!(format_source(&formatted, &Options::default()).unwrap(), formatted);
}
