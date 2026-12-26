#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Void,
    I32,
    I64,
    U32,
    F32,
    F64,
    F16,
    Bool,
    Vec2,
    Vec3,
    Vec4,
    Mat4,
    Tensor,
    Ptr,
    Str,
}

impl Ty {
    pub fn from_code(c: &str) -> Option<Self> {
        match c {
            "0" => Some(Ty::Void),
            "i" => Some(Ty::I32),
            "l" => Some(Ty::I64),
            "u" => Some(Ty::U32),
            "f" => Some(Ty::F32),
            "d" => Some(Ty::F64),
            "h" => Some(Ty::F16),
            "b" => Some(Ty::Bool),
            "z" => Some(Ty::Vec2),
            "v" => Some(Ty::Vec3),
            "w" => Some(Ty::Vec4),
            "x" => Some(Ty::Mat4),
            "t" => Some(Ty::Tensor),
            "p" => Some(Ty::Ptr),
            "s" => Some(Ty::Str),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Ty::Void => "0",
            Ty::I32 => "i",
            Ty::I64 => "l",
            Ty::U32 => "u",
            Ty::F32 => "f",
            Ty::F64 => "d",
            Ty::F16 => "h",
            Ty::Bool => "b",
            Ty::Vec2 => "z",
            Ty::Vec3 => "v",
            Ty::Vec4 => "w",
            Ty::Mat4 => "x",
            Ty::Tensor => "t",
            Ty::Ptr => "p",
            Ty::Str => "s",
        }
    }

    pub fn byte_size(self) -> usize {
        match self {
            Ty::Void => 0,
            Ty::Bool => 1,
            Ty::F16 => 2,
            Ty::I32 | Ty::U32 | Ty::F32 | Ty::Str => 4,
            Ty::I64 | Ty::F64 | Ty::Vec2 | Ty::Ptr => 8,
            Ty::Vec3 | Ty::Vec4 | Ty::Tensor => 16,
            Ty::Mat4 => 64,
        }
    }

    pub fn from_byte(b: u8) -> Option<Self> {
        Some(match b {
            0 => Ty::Void,
            1 => Ty::I32,
            2 => Ty::I64,
            3 => Ty::U32,
            4 => Ty::F32,
            5 => Ty::F64,
            6 => Ty::F16,
            7 => Ty::Bool,
            8 => Ty::Vec2,
            9 => Ty::Vec3,
            10 => Ty::Vec4,
            11 => Ty::Mat4,
            12 => Ty::Tensor,
            13 => Ty::Ptr,
            14 => Ty::Str,
            _ => return None,
        })
    }

    pub fn to_byte(self) -> u8 {
        match self {
            Ty::Void => 0,
            Ty::I32 => 1,
            Ty::I64 => 2,
            Ty::U32 => 3,
            Ty::F32 => 4,
            Ty::F64 => 5,
            Ty::F16 => 6,
            Ty::Bool => 7,
            Ty::Vec2 => 8,
            Ty::Vec3 => 9,
            Ty::Vec4 => 10,
            Ty::Mat4 => 11,
            Ty::Tensor => 12,
            Ty::Ptr => 13,
            Ty::Str => 14,
        }
    }

    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            Ty::I32 | Ty::I64 | Ty::U32 | Ty::F32 | Ty::F64 | Ty::F16
        )
    }

    pub fn is_float(self) -> bool {
        matches!(self, Ty::F32 | Ty::F64 | Ty::F16)
    }

    pub fn is_vec(self) -> bool {
        matches!(self, Ty::Vec2 | Ty::Vec3 | Ty::Vec4)
    }
}

pub fn col_type(col: char) -> Option<Ty> {
    match col {
        'p' | 'v' | 'r' | 's' | 'h' => Some(Ty::Vec3),
        'c' => Some(Ty::Vec4),
        'k' | 'f' | 'm' | 'g' => Some(Ty::U32),
        'e' => Some(Ty::F32),
        _ => None,
    }
}

pub mod caps {
    pub const WINDOW: u32 = 1;
    pub const OVERLAY: u32 = 2;
    pub const INPUT_READ: u32 = 4;
    pub const INPUT_INJECT: u32 = 8;
    pub const IPC: u32 = 16;
    pub const AUDIO: u32 = 32;
    pub const NET: u32 = 64;
    pub const FS_RO: u32 = 128;
    pub const FS_RW: u32 = 256;
    pub const GPU: u32 = 512;
}

#[derive(Clone, Debug)]
pub struct Span {
    pub line: usize, // 1-based
    pub col: usize,  // 1-based
    pub tok: usize,  // 0-based token index across file
    pub byte: usize, // 0-based byte offset of line start
    pub raw_line: String,
}

#[derive(Clone, Debug)]
pub enum Atom {
    Int(i64),
    Float(f64),
    Ident(String),
    Str(String),
}

impl Atom {
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Atom::Int(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Atom::Float(v) => Some(*v),
            Atom::Int(v) => Some(*v as f64),
            _ => None,
        }
    }
    pub fn as_str_like(&self) -> Option<&str> {
        match self {
            Atom::Ident(s) | Atom::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RawStmt {
    pub op: String,
    pub args: Vec<Atom>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ModuleHeader {
    pub id: String,
    pub version: u16,
    pub flags: u16,
}

#[derive(Clone, Debug)]
pub struct ArenaDecl {
    pub id: u32,
    pub bytes: usize,
    pub kind: u8,
    pub budget_bytes: Option<usize>,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct EcsTableDecl {
    pub id: u32,
    pub cap: usize,
    pub arena_id: u32,
    pub cols: Vec<char>,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct MeshDecl {
    pub id: u32,
    pub kind: u8,
    pub arena_id: u32,
    pub p0: i32,
    pub p1: i32,
    pub p2: i32,
}

#[derive(Clone, Debug)]
pub struct ShaderDecl {
    pub id: u32,
    pub kind: u8,
    pub roughness: i32,
    pub metallic: i32,
    pub exposure: i32,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct LightDecl {
    pub id: u32,
    pub kind: u8,
    pub pos: [f32; 3],
    pub intensity: f32,
}

#[derive(Clone, Debug)]
pub struct StreamDecl {
    pub arena_id: u32,
    pub chunk_size: i32,
    pub grid_r: i32,
    pub lod_levels: i32,
    pub vram_mb: i32,
}

impl StreamDecl {
    /// Deterministic worst-case resident footprint estimate (MB) across Chebyshev LOD rings.
    pub fn estimate_vram_mb(&self) -> f64 {
        let r = self.grid_r.clamp(0, 64);
        let lods = self.lod_levels.clamp(1, 32);
        let mut total = 0.0f64;
        for dz in -r..=r {
            for dx in -r..=r {
                let ring = dx.abs().max(dz.abs());
                let lod = if ring <= 1 { 0 } else { (ring - 1).min(lods - 1) };
                let mb = match lod {
                    0 => 2.0,
                    1 => 0.7,
                    2 => 0.24,
                    k => 2.0 / 4.0f64.powi(k),
                };
                total += mb;
            }
        }
        total
    }
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub id: u32,
    pub ret: Ty,
    pub params: Vec<Ty>,
    pub body: Vec<RawStmt>,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct FfiImport {
    pub id: u32,
    pub str_id: u32,
    pub ret: Ty,
    pub params: Vec<Ty>,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub header: ModuleHeader,
    pub caps: u32,
    pub cap_line: Option<(usize, String)>,
    pub strings: Vec<(u32, String)>,
    pub arenas: Vec<ArenaDecl>,
    pub ecs_tables: Vec<EcsTableDecl>,
    pub fixed_hz: u32,
    pub gpu: Option<(u8, u32, u32, u32)>,
    pub meshes: Vec<MeshDecl>,
    pub shaders: Vec<ShaderDecl>,
    pub lights: Vec<LightDecl>,
    pub camera: Option<([f32; 3], [f32; 3], f32, f32, f32)>,
    pub stream: Option<StreamDecl>,
    pub batches: Vec<(u32, u32, u32)>, // (tbl_id, mesh_id, shd_id)
    pub ffi_imports: Vec<FfiImport>,
    pub ffi_exports: Vec<(u32, u32)>,
    pub fns: Vec<FnDecl>,
    pub stmts: Vec<RawStmt>, // complete flat statement stream (in order)
}

impl Program {
    pub fn get_string(&self, sid: u32) -> Option<&str> {
        self.strings
            .iter()
            .find(|(id, _)| *id == sid)
            .map(|(_, s)| s.as_str())
    }
    pub fn has_arena(&self, aid: u32) -> bool {
        self.arenas.iter().any(|a| a.id == aid)
    }
    pub fn get_arena(&self, aid: u32) -> Option<&ArenaDecl> {
        self.arenas.iter().find(|a| a.id == aid)
    }
    pub fn get_table(&self, tid: u32) -> Option<&EcsTableDecl> {
        self.ecs_tables.iter().find(|t| t.id == tid)
    }
    pub fn get_mesh(&self, mid: u32) -> Option<&MeshDecl> {
        self.meshes.iter().find(|m| m.id == mid)
    }
    pub fn get_shader(&self, sid: u32) -> Option<&ShaderDecl> {
        self.shaders.iter().find(|s| s.id == sid)
    }
}
