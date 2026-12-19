use carrot_fmt::{Options, format_source};

#[test]
fn c_records_and_callback_types_format_without_changing_the_program() {
    let source = r#"type Callback=c fn(i32,CPtr<CVoid>,...):i32
union Number:C{i:i32,f:f32}
struct Packed:C,Copy repr(packed(2)){tag:u8,value:i32}
fn main(){unsafe{let p=0 as c fn():()
let values=List<c fn(i32):i32>.new()}}
"#;
    let formatted = format_source(source, &Options::default()).unwrap();
    assert!(formatted.contains("c fn(i32, CPtr<CVoid>, ...): i32"));
    assert!(formatted.contains("union Number : C"));
    assert!(formatted.contains("repr(packed(2))"));
    assert_eq!(format_source(&formatted, &Options::default()).unwrap(), formatted);
}

#[test]
fn c_layout_markers_are_preserved_with_order_and_packing() {
    let source = "struct Point:C,Copy{x:f64,y:f64}\nstruct Packet:Copy,C repr(packed(2)){tag:u8,value:i32}\nunion Value:C{i:i32,f:f32}\n";
    let formatted = format_source(source, &Options::default()).unwrap();
    assert!(formatted.contains("struct Point : C, Copy"));
    assert!(formatted.contains("struct Packet : Copy, C repr(packed(2))"));
    assert!(formatted.contains("union Value : C"));
    assert!(!formatted.contains("repr(C"));
    assert_eq!(format_source(&formatted, &Options::default()).unwrap(), formatted);
}
