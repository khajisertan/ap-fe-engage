//! Serialization and readback for native inventory snapshots.
use engage::app::{
    stream_2::{IStream_2Methods, Stream_2},
    transporter::Transporter,
    unititemlist::{IUnitItemListMethods, UnitItemList},
};
use unity::{Array, Cast, ClassIdentity};

pub(crate) fn encode(capacity: i32, write: impl FnOnce(Stream_2)) -> Result<Vec<u8>, String> {
    let stream = Stream_2::new_2(capacity);
    if stream.is_null() {
        return Err("Inventory stream unavailable".into());
    }
    write(stream);
    let position = stream.get_position();
    let buffer = stream.get_m_buffer();
    let data = if buffer.is_null() || position <= 0 || position > capacity {
        None
    } else {
        buffer
            .as_slice()
            .get(..position as usize)
            .map(<[u8]>::to_vec)
    };
    stream.dispose();
    data.ok_or_else(|| "Inventory stream bounds changed".into())
}

pub(crate) fn unit_bytes(items: UnitItemList) -> Result<Vec<u8>, String> {
    encode(4096, |stream| items.serialize(stream))
}

pub(crate) fn convoy_bytes() -> Result<Vec<u8>, String> {
    if Transporter::class().raw().static_fields.is_null() || Transporter::s_data().is_null() {
        return Err("Native convoy unavailable".into());
    }
    encode(131_072, |stream| Transporter::serialize(stream))
}

pub(crate) fn decode_unit(bytes: &[u8], items: UnitItemList) -> Result<(), String> {
    decode(bytes, |stream| items.deserialize(stream))?;
    if unit_bytes(items)? != bytes {
        return Err("Unit inventory failed native serialization readback".into());
    }
    Ok(())
}

pub(crate) fn decode(bytes: &[u8], read_image: impl FnOnce(Stream_2)) -> Result<(), String> {
    let buffer = Array::from_slice(bytes).ok_or("Cannot allocate inventory buffer")?;
    let stream = Stream_2::new_3(buffer);
    if stream.is_null() {
        return Err("Inventory read stream unavailable".into());
    }
    read_image(stream);
    let read = stream.get_position();
    stream.dispose();
    if read as usize != bytes.len() {
        return Err("Native inventory stream was not fully consumed".into());
    }
    Ok(())
}
