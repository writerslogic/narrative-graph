//! Hand-encoded ONNX protobuf pieces for model-loading tests.

fn varint(mut value: u64, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub(crate) fn varint_field(tag: u64, value: u64, out: &mut Vec<u8>) {
    varint(tag << 3, out);
    varint(value, out);
}

pub(crate) fn bytes_field(tag: u64, value: &[u8], out: &mut Vec<u8>) {
    varint(tag << 3 | 2, out);
    varint(value.len() as u64, out);
    out.extend_from_slice(value);
}

pub(crate) fn value_info(name: &str, element: u64, dims: &[Result<u64, &str>]) -> Vec<u8> {
    let mut shape = Vec::new();
    for dim in dims {
        let mut one = Vec::new();
        match dim {
            Ok(size) => varint_field(1, *size, &mut one),
            Err(symbol) => bytes_field(2, symbol.as_bytes(), &mut one),
        }
        bytes_field(1, &one, &mut shape);
    }
    let mut tensor = Vec::new();
    varint_field(1, element, &mut tensor);
    bytes_field(2, &shape, &mut tensor);
    let mut kind = Vec::new();
    bytes_field(1, &tensor, &mut kind);
    let mut info = Vec::new();
    bytes_field(1, name.as_bytes(), &mut info);
    bytes_field(2, &kind, &mut info);
    info
}
