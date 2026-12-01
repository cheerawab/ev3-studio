//! `.rbf` image layout (lms2012 `IMGHEAD` / `OBJHEAD`):
//!
//! ```text
//! IMGHEAD  'L''E''G''O'  u32 image size  u16 version(104)  u16 objects  u32 global bytes   (16 bytes)
//! OBJHEAD  u32 offset to instructions  u16 owner  u16 trigger count  u32 local bytes      (12 bytes each)
//! code     object 1 .. object N
//! ```
//! VMTHREAD: owner 0, triggers 0. SUBCALL: owner 0, triggers 1, code starts with the parameter
//! count and one type byte per parameter (strings: type byte + size byte). BLOCK: owner = id of
//! the owning object, triggers = trigger count. Objects are numbered from 1; object 1 is started
//! when the program starts.

use serde::{Deserialize, Serialize};

pub const IMGHEAD_SIZE: usize = 16;
pub const OBJHEAD_SIZE: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectKind {
    VmThread,
    /// Parameter type bytes (`IN_8` = 0x80 ... `IO_S` = 0xC4); string types are followed by
    /// their size, which is included in `params`.
    SubCall { params: Vec<u8> },
    Block { owner: u16, triggers: u16 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Object {
    pub name: String,
    pub kind: ObjectKind,
    pub local_bytes: u32,
    /// Instructions (for SUBCALL without the parameter preamble, which is added on write).
    pub code: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub version: u16,
    pub global_bytes: u32,
    pub objects: Vec<Object>,
}

impl Image {
    pub fn new(global_bytes: u32, objects: Vec<Object>) -> Self {
        Image { version: crate::opcodes::BYTECODE_VERSION, global_bytes, objects }
    }

    /// Serialises the image (`.rbf` file contents).
    pub fn to_bytes(&self) -> Vec<u8> {
        let head = IMGHEAD_SIZE + OBJHEAD_SIZE * self.objects.len();
        let mut code = vec![];
        let mut heads = vec![];
        for o in &self.objects {
            let offset = (head + code.len()) as u32;
            let (owner, trig) = match &o.kind {
                ObjectKind::VmThread => (0u16, 0u16),
                ObjectKind::SubCall { params } => {
                    code.push(count_params(params) as u8);
                    code.extend_from_slice(params);
                    (0, 1)
                }
                ObjectKind::Block { owner, triggers } => (*owner, *triggers),
            };
            code.extend_from_slice(&o.code);
            heads.extend_from_slice(&offset.to_le_bytes());
            heads.extend_from_slice(&owner.to_le_bytes());
            heads.extend_from_slice(&trig.to_le_bytes());
            heads.extend_from_slice(&o.local_bytes.to_le_bytes());
        }
        let size = (head + code.len()) as u32;
        let mut out = Vec::with_capacity(size as usize);
        out.extend_from_slice(b"LEGO");
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&(self.objects.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.global_bytes.to_le_bytes());
        out.extend_from_slice(&heads);
        out.extend_from_slice(&code);
        out
    }
}

/// Number of parameters in a SUBCALL type list (string types carry an extra size byte).
pub fn count_params(types: &[u8]) -> usize {
    let mut i = 0;
    let mut n = 0;
    while i < types.len() {
        let t = types[i];
        i += if t & 0x07 == 0x04 { 2 } else { 1 };
        n += 1;
    }
    n
}

/// Parsed header information of an image (what the VM needs).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageInfo {
    pub size: u32,
    pub version: u16,
    pub global_bytes: u32,
    pub objects: Vec<ObjHeader>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjHeader {
    pub offset: u32,
    pub owner: u16,
    pub triggers: u16,
    pub local_bytes: u32,
}

impl ObjHeader {
    pub fn is_subcall(&self) -> bool {
        self.owner == 0 && self.triggers == 1
    }
    pub fn is_vmthread(&self) -> bool {
        self.owner == 0 && self.triggers == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    TooShort,
    BadMagic,
    BadSize { header: u32, actual: usize },
    BadObject(usize),
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageError::TooShort => write!(f, "image too short"),
            ImageError::BadMagic => write!(f, "not an .rbf image (missing 'LEGO')"),
            ImageError::BadSize { header, actual } => write!(f, "image size {header} in header but file has {actual} bytes"),
            ImageError::BadObject(i) => write!(f, "object {i} points outside the image"),
        }
    }
}
impl std::error::Error for ImageError {}

pub fn parse_header(b: &[u8]) -> Result<ImageInfo, ImageError> {
    if b.len() < IMGHEAD_SIZE {
        return Err(ImageError::TooShort);
    }
    if &b[0..4] != b"LEGO" {
        return Err(ImageError::BadMagic);
    }
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let size = u32_at(4);
    if size as usize != b.len() {
        return Err(ImageError::BadSize { header: size, actual: b.len() });
    }
    let n = u16_at(10) as usize;
    if b.len() < IMGHEAD_SIZE + n * OBJHEAD_SIZE {
        return Err(ImageError::TooShort);
    }
    let mut objects = vec![];
    for i in 0..n {
        let p = IMGHEAD_SIZE + i * OBJHEAD_SIZE;
        let h = ObjHeader { offset: u32_at(p), owner: u16_at(p + 4), triggers: u16_at(p + 6), local_bytes: u32_at(p + 8) };
        if h.offset as usize >= b.len() {
            return Err(ImageError::BadObject(i + 1));
        }
        objects.push(h);
    }
    Ok(ImageInfo { size, version: u16_at(8), global_bytes: u32_at(12), objects })
}
