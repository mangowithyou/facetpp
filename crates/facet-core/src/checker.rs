use crate::ast::*;
use crate::diag::{Diagnostic, Patch};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
enum RegState {
    Live,
    Moved(usize, String, u32), // moved at line, original line text, destination reg
    Dropped(usize),            // dropped at line
}

#[derive(Clone, Debug)]
struct RegInfo {
    ty: Ty,
    arena_id: Option<u32>,
    epoch: u32,
    len: Option<usize>,
    state: RegState,
    borrows: usize,
    borrow_of: Option<u32>, // if this reg is a borrow token of another reg
    def_line: usize,
    def_raw: String,
    def_op: String,
}

fn diag_err(
    file: &str,
    stmt: &RawStmt,
    err: &str,
    id_kv: Vec<(String, i64)>,
    got: String,
    want: String,
    patch: Option<Patch>,
) -> Diagnostic {
    Diagnostic {
        err: err.into(),
        sev: "error".into(),
        file: file.into(),
        line: stmt.span.line,
        col: stmt.span.col,
        tok: stmt.span.tok,
        byte: stmt.span.byte,
        op: stmt.op.clone(),
        id_kv,
        got,
        want,
        patch,
    }
}

fn check_arity(file: &str, s: &RawStmt, min: usize, max: usize) -> Option<Diagnostic> {
    if s.args.len() < min || s.args.len() > max {
        Some(diag_err(
            file,
            s,
            "E_ARITY",
            vec![],
            format!("argc={}", s.args.len()),
            if min == max {
                format!("argc={}", min)
            } else {
                format!("argc={}..{}", min, max)
            },
            None,
        ))
    } else {
        None
    }
}

fn cap_patch(prog_cap_line: &Option<(usize, String)>, current_caps: u32, need: u32, first_line: usize, op: &str) -> Patch {
    let merged = current_caps | need;
    if let Some((ln, old)) = prog_cap_line {
        Patch {
            kind: "replace_line".into(),
            line: *ln,
            old: old.clone(),
            new: format!("P {}", merged),
            why: format!("grant required capability bit {} for {}", need, op),
        }
    } else {
        Patch {
            kind: "insert_before".into(),
            line: first_line.max(2),
            old: "".into(),
            new: format!("P {}", merged),
            why: format!("declare capability mask including bit {} for {}", need, op),
        }
    }
}

pub fn check_and_build(file: &str, stmts: Vec<RawStmt>) -> Result<Program, Vec<Diagnostic>> {
    let mut diags = Vec::new();
    let mut header = ModuleHeader {
        id: "unnamed".into(),
        version: 1,
        flags: 1,
    };
    let mut cap_mask = 0u32;
    let mut cap_line: Option<(usize, String)> = None;
    let mut strings: Vec<(u32, String)> = Vec::new();
    let mut arenas: Vec<ArenaDecl> = Vec::new();
    let mut ecs_tables: Vec<EcsTableDecl> = Vec::new();
    let mut fixed_hz = 60u32;
    let mut gpu = None;
    let mut meshes = Vec::new();
    let mut shaders = Vec::new();
    let mut lights = Vec::new();
    let mut camera = None;
    let mut stream: Option<StreamDecl> = None;
    let mut batches = Vec::new();
    let mut ffi_imports: Vec<FfiImport> = Vec::new();
    let mut ffi_exports = Vec::new();
    let mut fns: Vec<FnDecl> = Vec::new();

    // Pass 1: collect top-level declarations (arenas, strings, tables, caps, fn signatures)
    let mut cur_fn: Option<FnDecl> = None;
    let mut seen_header = false;

    for s in &stmts {
        match s.op.as_str() {
            "m" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let id = s.args[0].as_str_like().unwrap_or("unnamed").to_string();
                let ver_raw = s.args[1].as_i64().unwrap_or(0);
                let ver = ver_raw as u16;
                let flags = s.args[2].as_i64().unwrap_or(0) as u16;
                if ver_raw != 1 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_SYNTAX",
                        vec![],
                        format!("ver={}", ver_raw),
                        "ver=1".into(),
                        Some(Patch {
                            kind: "replace_line".into(),
                            line: s.span.line,
                            old: s.span.raw_line.clone(),
                            new: format!("m {} 1 {}", id, flags),
                            why: "set Facet++ spec version to 1".into(),
                        }),
                    ));
                }
                header = ModuleHeader { id, version: ver, flags };
                seen_header = true;
            }
            "P" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                if let Some(m) = s.args[0].as_i64() {
                    if m < 0 {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_SYNTAX",
                            vec![],
                            format!("mask={}", m),
                            "mask>=0".into(),
                            None,
                        ));
                    } else {
                        cap_mask = m as u32;
                        cap_line = Some((s.span.line, s.span.raw_line.clone()));
                    }
                }
            }
            "S" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                if let (Some(id), Some(val)) = (s.args[0].as_i64(), s.args[1].as_str_like()) {
                    strings.push((id as u32, val.to_string()));
                }
            }
            "A" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                if let (Some(id), Some(bytes), Some(kind)) = (
                    s.args[0].as_i64(),
                    s.args[1].as_i64(),
                    s.args[2].as_i64(),
                ) {
                    if bytes <= 0 {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ARENA_OOB",
                            vec![("arena".into(), id)],
                            format!("bytes={}", bytes),
                            "bytes>0".into(),
                            Some(Patch {
                                kind: "replace_line".into(),
                                line: s.span.line,
                                old: s.span.raw_line.clone(),
                                new: format!("A {} 65536 {}", id, kind.clamp(0, 4)),
                                why: "arena byte capacity must be positive".into(),
                            }),
                        ));
                    } else {
                        arenas.push(ArenaDecl {
                            id: id as u32,
                            bytes: bytes as usize,
                            kind: kind as u8,
                            budget_bytes: None,
                            line: s.span.line,
                        });
                    }
                }
            }
            "lk" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                if let (Some(aid), Some(b)) = (s.args[0].as_i64(), s.args[1].as_i64()) {
                    if b < 0 {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ARENA_OOB",
                            vec![("arena".into(), aid)],
                            format!("budget={}", b),
                            "budget>=0".into(),
                            None,
                        ));
                    } else if let Some(a) = arenas.iter_mut().find(|a| a.id == aid as u32) {
                        a.budget_bytes = Some(b as usize);
                    } else {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ARENA_UNKNOWN",
                            vec![("arena".into(), aid)],
                            format!("arena={}", aid),
                            "declared_arena".into(),
                            None,
                        ));
                    }
                }
            }
            "E" => {
                if let Some(d) = check_arity(file, s, 5, 20) {
                    diags.push(d);
                    continue;
                }
                let tid = s.args[0].as_i64().unwrap_or(-1);
                let cap = s.args[1].as_i64().unwrap_or(0);
                let aid = s.args[2].as_i64().unwrap_or(-1);
                let ncols_i = s.args[3].as_i64().unwrap_or(-1);
                if ncols_i < 0 || (ncols_i as usize) != s.args.len() - 4 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ARITY",
                        vec![("table".into(), tid)],
                        format!("cols={}", s.args.len() - 4),
                        format!("cols={}", ncols_i),
                        None,
                    ));
                    continue;
                }
                let ncols = ncols_i as usize;
                let mut cols = Vec::with_capacity(ncols);
                for c_atom in &s.args[4..] {
                    if let Some(cs) = c_atom.as_str_like() {
                        if cs.len() == 1 {
                            if let Some(ch) = cs.chars().next() {
                                if col_type(ch).is_some() {
                                    cols.push(ch);
                                    continue;
                                }
                            }
                        }
                    }
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ECS_COL",
                        vec![("table".into(), tid)],
                        format!("{:?}", c_atom),
                        "one of p,v,r,s,h,c,k,f,e,m,g".into(),
                        None,
                    ));
                }
                if cap < 0 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_SYNTAX",
                        vec![("table".into(), tid)],
                        format!("cap={}", cap),
                        "cap>=0".into(),
                        None,
                    ));
                    continue;
                }
                ecs_tables.push(EcsTableDecl {
                    id: tid as u32,
                    cap: cap as usize,
                    arena_id: aid as u32,
                    cols,
                    line: s.span.line,
                });
            }
            "F" => {
                if let Some(d) = check_arity(file, s, 4, 20) {
                    diags.push(d);
                    continue;
                }
                let fid = s.args[0].as_i64().unwrap_or(0) as u32;
                let str_id = s.args[1].as_i64().unwrap_or(0) as u32;
                let ret = s.args[2]
                    .as_str_like()
                    .and_then(Ty::from_code)
                    .or_else(|| if s.args[2].as_i64() == Some(0) { Some(Ty::Void) } else { None })
                    .unwrap_or(Ty::Void);
                let argc_i = s.args[3].as_i64().unwrap_or(-1);
                if argc_i < 0 || (argc_i as usize) != s.args.len() - 4 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ARITY",
                        vec![("ffi".into(), fid as i64)],
                        format!("argc={}", s.args.len() - 4),
                        format!("argc={}", argc_i),
                        None,
                    ));
                    continue;
                }
                let mut params = Vec::with_capacity(s.args.len() - 4);
                for p in s.args.iter().skip(4) {
                    if let Some(t) = p.as_str_like().and_then(Ty::from_code) {
                        params.push(t);
                    }
                }
                ffi_imports.push(FfiImport {
                    id: fid,
                    str_id,
                    ret,
                    params,
                });
            }
            "D" => {
                if let Some(d) = check_arity(file, s, 3, 20) {
                    diags.push(d);
                    continue;
                }
                let fid = s.args[0].as_i64().unwrap_or(0) as u32;
                let ret = s.args[1]
                    .as_str_like()
                    .and_then(Ty::from_code)
                    .or_else(|| if s.args[1].as_i64() == Some(0) { Some(Ty::Void) } else { None })
                    .unwrap_or(Ty::Void);
                let argc_i = s.args[2].as_i64().unwrap_or(-1);
                if argc_i < 0 || (argc_i as usize) != s.args.len() - 3 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ARITY",
                        vec![("fn".into(), fid as i64)],
                        format!("argc={}", s.args.len() - 3),
                        format!("argc={}", argc_i),
                        None,
                    ));
                    continue;
                }
                let mut params = Vec::with_capacity(s.args.len() - 3);
                for p in s.args.iter().skip(3) {
                    if let Some(t) = p.as_str_like().and_then(Ty::from_code) {
                        params.push(t);
                    }
                }
                if cur_fn.is_some() {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_SYNTAX",
                        vec![("fn".into(), fid as i64)],
                        "nested_fn".into(),
                        "Q_before_D".into(),
                        Some(Patch {
                            kind: "insert_before".into(),
                            line: s.span.line,
                            old: "".into(),
                            new: "Q".into(),
                            why: "close previous function before starting a new one".into(),
                        }),
                    ));
                }
                cur_fn = Some(FnDecl {
                    id: fid,
                    ret,
                    params,
                    body: Vec::new(),
                    line: s.span.line,
                });
            }
            "Q" => {
                if let Some(f) = cur_fn.take() {
                    fns.push(f);
                } else {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_SYNTAX",
                        vec![],
                        "stray_Q".into(),
                        "matching_D".into(),
                        Some(Patch {
                            kind: "delete_line".into(),
                            line: s.span.line,
                            old: "Q".into(),
                            new: "".into(),
                            why: "remove unmatched function terminator".into(),
                        }),
                    ));
                }
            }
            _ => {
                if let Some(f) = cur_fn.as_mut() {
                    f.body.push(s.clone());
                }
            }
        }
    }

    if let Some(f) = cur_fn.take() {
        diags.push(Diagnostic {
            err: "E_SYNTAX".into(),
            sev: "error".into(),
            file: file.into(),
            line: stmts.last().map(|s| s.span.line).unwrap_or(1),
            col: 1,
            tok: stmts.last().map(|s| s.span.tok).unwrap_or(0),
            byte: stmts.last().map(|s| s.span.byte).unwrap_or(0),
            op: "D".into(),
            id_kv: vec![("fn".into(), f.id as i64)],
            got: "unterminated_fn".into(),
            want: "Q".into(),
            patch: None,
        });
    }

    if !seen_header {
        diags.push(Diagnostic {
            err: "E_SYNTAX".into(),
            sev: "error".into(),
            file: file.into(),
            line: 1,
            col: 1,
            tok: 0,
            byte: 0,
            op: "m".into(),
            id_kv: vec![],
            got: "missing_module_header".into(),
            want: "m <id> 1 <flags>".into(),
            patch: Some(Patch {
                kind: "insert_before".into(),
                line: 1,
                old: "".into(),
                new: "m app 1 1".into(),
                why: "insert canonical module header".into(),
            }),
        });
    }

    let fn_sigs: HashMap<u32, (Ty, Vec<Ty>)> = fns
        .iter()
        .map(|f| (f.id, (f.ret, f.params.clone())))
        .collect();
    let ffi_sigs: HashMap<u32, (Ty, Vec<Ty>)> = ffi_imports
        .iter()
        .map(|f| (f.id, (f.ret, f.params.clone())))
        .collect();

    // Arena usage & epochs
    let mut arena_used: HashMap<u32, usize> = HashMap::new();
    let mut arena_epoch: HashMap<u32, u32> = HashMap::new();
    let arena_map: HashMap<u32, &ArenaDecl> = arenas.iter().map(|a| (a.id, a)).collect();

    for a in &arenas {
        arena_used.insert(a.id, 0);
        arena_epoch.insert(a.id, 0);
    }

    // Check ECS table arena allocation
    for t in &ecs_tables {
        if let Some(a) = arena_map.get(&t.arena_id) {
            let row_bytes: usize = t
                .cols
                .iter()
                .filter_map(|&c| col_type(c).map(|ty| ty.byte_size()))
                .sum();
            let total_need = row_bytes
                .checked_mul(t.cap)
                .and_then(|need| {
                    let used = arena_used.entry(t.arena_id).or_insert(0);
                    used.checked_add(need)
                });
            if total_need.map_or(true, |tot| tot > a.bytes) {
                let target_bytes = total_need.and_then(|tot| tot.checked_add(4095)).map(|tot| tot & !4095);
                diags.push(Diagnostic {
                    err: "E_ARENA_OOB".into(),
                    sev: "error".into(),
                    file: file.into(),
                    line: t.line,
                    col: 1,
                    tok: 0,
                    byte: 0,
                    op: "E".into(),
                    id_kv: vec![("arena".into(), t.arena_id as i64), ("table".into(), t.id as i64)],
                    got: total_need.map(|n| format!("need={}", n)).unwrap_or_else(|| "need=overflow".into()),
                    want: total_need
                        .map(|n| format!("bytes>={}", n))
                        .unwrap_or_else(|| "valid_size".into()),
                    patch: target_bytes.map(|tb| Patch {
                        kind: "replace_line".into(),
                        line: a.line,
                        old: format!("A {} {} {}", a.id, a.bytes, a.kind),
                        new: format!("A {} {} {}", a.id, tb, a.kind),
                        why: format!("grow arena {} to fit ECS table {}", a.id, t.id),
                    }),
                });
            } else if let Some(tot) = total_need {
                arena_used.insert(t.arena_id, tot);
            }
        } else {
            diags.push(Diagnostic {
                err: "E_ARENA_UNKNOWN".into(),
                sev: "error".into(),
                file: file.into(),
                line: t.line,
                col: 1,
                tok: 0,
                byte: 0,
                op: "E".into(),
                id_kv: vec![("arena".into(), t.arena_id as i64), ("table".into(), t.id as i64)],
                got: format!("arena={}", t.arena_id),
                want: "declared_arena".into(),
                patch: None,
            });
        }
    }

    // Pass 2: validate every statement (flat globals + per-function register/ownership/type tracking)
    let mut regs: HashMap<u32, RegInfo> = HashMap::new();
    let mut in_fn: Option<FnDecl> = None;
    let mut fn_labels: HashSet<u32> = HashSet::new();
    let mut fn_jumps: Vec<(u32, RawStmt)> = Vec::new();
    let mut loop_depth = 0usize;

    let check_reg_live = |r: u32,
                          s: &RawStmt,
                          regs: &HashMap<u32, RegInfo>,
                          arena_epoch: &HashMap<u32, u32>,
                          diags: &mut Vec<Diagnostic>|
     -> Option<RegInfo> {
        let info = match regs.get(&r) {
            Some(i) => i.clone(),
            None => {
                diags.push(diag_err(
                    file,
                    s,
                    "E_BAD_REG",
                    vec![("reg".into(), r as i64)],
                    format!("undef_reg={}", r),
                    "defined_reg".into(),
                    None,
                ));
                return None;
            }
        };
        match info.state {
            RegState::Moved(mv_line, mv_raw, mv_dst) => {
                let patch = Some(Patch {
                    kind: "replace_line".into(),
                    line: mv_line,
                    old: mv_raw,
                    new: format!("cp {} {}", mv_dst, r),
                    why: format!("replace move with copy so reg {} remains live", r),
                });
                diags.push(diag_err(
                    file,
                    s,
                    "E_USE_AFTER_MOVE",
                    vec![("reg".into(), r as i64), ("moved_line".into(), mv_line as i64)],
                    format!("reg={} moved_at={}", r, mv_line),
                    "live_reg".into(),
                    patch,
                ));
                return None;
            }
            RegState::Dropped(dr_line) => {
                diags.push(diag_err(
                    file,
                    s,
                    "E_USE_AFTER_RESET",
                    vec![("reg".into(), r as i64), ("drop_line".into(), dr_line as i64)],
                    format!("reg={} dropped_at={}", r, dr_line),
                    "live_reg".into(),
                    None,
                ));
                return None;
            }
            RegState::Live => {}
        }
        if let Some(aid) = info.arena_id {
            let cur_ep = arena_epoch.get(&aid).copied().unwrap_or(0);
            if info.epoch < cur_ep {
                diags.push(diag_err(
                    file,
                    s,
                    "E_USE_AFTER_RESET",
                    vec![("reg".into(), r as i64), ("arena".into(), aid as i64)],
                    format!("handle_epoch={} arena_epoch={}", info.epoch, cur_ep),
                    format!("epoch={}", cur_ep),
                    Some(Patch {
                        kind: "delete_line".into(),
                        line: s.span.line,
                        old: s.span.raw_line.clone(),
                        new: "".into(),
                        why: format!("remove use of handle invalidated by rs {}", aid),
                    }),
                ));
                return None;
            }
        }
        Some(info)
    };

    // Keep track of exact `mv` line text so E_USE_AFTER_MOVE emits an exact drop-in replace_line patch
    let mut moved_line_info: HashMap<u32, (usize, String, u32)> = HashMap::new();
    let mut reset_line_info: HashMap<u32, (usize, String)> = HashMap::new();

    for s in &stmts {
        match s.op.as_str() {
            "m" | "P" | "S" | "A" | "lk" | "E" | "F" => {}
            "D" => {
                regs.clear();
                fn_labels.clear();
                fn_jumps.clear();
                moved_line_info.clear();
                loop_depth = 0;
                let fid = s.args.first().and_then(|a| a.as_i64()).unwrap_or(0) as u32;
                let found = fns.iter().find(|f| f.id == fid).cloned();
                if let Some(ref f) = found {
                    for (idx, &pty) in f.params.iter().enumerate() {
                        regs.insert(
                            idx as u32,
                            RegInfo {
                                ty: pty,
                                arena_id: None,
                                epoch: 0,
                                len: None,
                                state: RegState::Live,
                                borrows: 0,
                                borrow_of: None,
                                def_line: s.span.line,
                                def_raw: s.span.raw_line.clone(),
                                def_op: "D".into(),
                            },
                        );
                    }
                    for stmt_in in &f.body {
                        if stmt_in.op == "L" {
                            if let Some(lbl) = stmt_in.args.first().and_then(|a| a.as_i64()) {
                                fn_labels.insert(lbl as u32);
                            }
                        }
                    }
                }
                in_fn = found;
            }
            "Q" => {
                for (lbl, jstmt) in fn_jumps.drain(..) {
                    if !fn_labels.contains(&lbl) {
                        diags.push(diag_err(
                            file,
                            &jstmt,
                            "E_UNKNOWN_LBL",
                            vec![("label".into(), lbl as i64)],
                            format!("label={}", lbl),
                            "declared_label".into(),
                            None,
                        ));
                    }
                }
                if loop_depth > 0 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_SYNTAX",
                        vec![],
                        format!("unclosed_loops={}", loop_depth),
                        "matching_nl".into(),
                        Some(Patch {
                            kind: "insert_before".into(),
                            line: s.span.line,
                            old: "".into(),
                            new: "nl".into(),
                            why: "close unclosed lp loop".into(),
                        }),
                    ));
                }
                regs.clear();
                moved_line_info.clear();
                in_fn = None;
            }
            "a" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let aid = s.args[1].as_i64().unwrap_or(0) as u32;
                let ty = s.args[2].as_str_like().and_then(Ty::from_code);
                let cnt = s.args[3].as_i64().unwrap_or(0);
                let ty = match ty {
                    Some(t) => t,
                    None => {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_TYPE_MISMATCH",
                            vec![("arena".into(), aid as i64)],
                            format!("{:?}", s.args[2]),
                            "valid_type_code".into(),
                            None,
                        ));
                        continue;
                    }
                };
                if let Some(a) = arena_map.get(&aid) {
                    let need_opt = (cnt >= 0)
                        .then(|| cnt as usize)
                        .and_then(|n| ty.byte_size().checked_mul(n))
                        .and_then(|b| b.checked_add(15))
                        .map(|b| b & !15);
                    let used = arena_used.entry(aid).or_insert(0);
                    let tot_opt = need_opt.and_then(|n| used.checked_add(n));
                    if cnt <= 0 || tot_opt.map_or(true, |tot| tot > a.bytes) {
                        let new_cnt = ((a.bytes.saturating_sub(*used)) / ty.byte_size().max(1)).max(1);
                        let got_str = need_opt
                            .map(|n| format!("need={} avail={}", n, a.bytes.saturating_sub(*used)))
                            .unwrap_or_else(|| format!("need=overflow avail={}", a.bytes.saturating_sub(*used)));
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ARENA_OOB",
                            vec![("arena".into(), aid as i64), ("reg".into(), dst as i64)],
                            got_str,
                            format!("bytes<={}", a.bytes),
                            Some(Patch {
                                kind: "replace_line".into(),
                                line: s.span.line,
                                old: s.span.raw_line.clone(),
                                new: format!("a {} {} {} {}", dst, aid, ty.code(), new_cnt),
                                why: "clamp allocation count to remaining arena capacity".into(),
                            }),
                        ));
                    } else if let Some(tot) = tot_opt {
                        *used = tot;
                    }
                    let ep = arena_epoch.get(&aid).copied().unwrap_or(0);
                    regs.insert(
                        dst,
                        RegInfo {
                            ty: Ty::Ptr,
                            arena_id: Some(aid),
                            epoch: ep,
                            len: Some(cnt.max(0) as usize),
                            state: RegState::Live,
                            borrows: 0,
                            borrow_of: None,
                            def_line: s.span.line,
                            def_raw: s.span.raw_line.clone(),
                            def_op: "a".into(),
                        },
                    );
                } else {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ARENA_UNKNOWN",
                        vec![("arena".into(), aid as i64)],
                        format!("arena={}", aid),
                        "declared_arena".into(),
                        None,
                    ));
                }
            }
            "mv" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let src = s.args[1].as_i64().unwrap_or(0) as u32;
                if let Some(info) = check_reg_live(src, s, &regs, &arena_epoch, &mut diags) {
                    moved_line_info.insert(src, (s.span.line, s.span.raw_line.clone(), dst));
                    if let Some(sr) = regs.get_mut(&src) {
                        sr.state = RegState::Moved(s.span.line, s.span.raw_line.clone(), dst);
                    }
                    let mut ninfo = info;
                    ninfo.def_line = s.span.line;
                    ninfo.def_raw = s.span.raw_line.clone();
                    ninfo.def_op = "mv".into();
                    ninfo.borrows = 0;
                    regs.insert(dst, ninfo);
                }
            }
            "cp" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let src = s.args[1].as_i64().unwrap_or(0) as u32;
                if let Some(info) = check_reg_live(src, s, &regs, &arena_epoch, &mut diags) {
                    let mut ninfo = info;
                    ninfo.def_line = s.span.line;
                    ninfo.def_raw = s.span.raw_line.clone();
                    ninfo.def_op = "cp".into();
                    ninfo.borrows = 0;
                    ninfo.borrow_of = None;
                    regs.insert(dst, ninfo);
                }
            }
            "br" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let src = s.args[1].as_i64().unwrap_or(0) as u32;
                if let Some(info) = check_reg_live(src, s, &regs, &arena_epoch, &mut diags) {
                    if let Some(sr) = regs.get_mut(&src) {
                        sr.borrows += 1;
                    }
                    let mut ninfo = info;
                    ninfo.borrow_of = Some(src);
                    ninfo.def_line = s.span.line;
                    ninfo.def_raw = s.span.raw_line.clone();
                    ninfo.def_op = "br".into();
                    regs.insert(dst, ninfo);
                }
            }
            "dr" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                let r = s.args[0].as_i64().unwrap_or(0) as u32;
                let mut released = None;
                if let Some(info) = regs.get_mut(&r) {
                    released = info.borrow_of.take();
                    info.state = RegState::Dropped(s.span.line);
                }
                if let Some(owner) = released {
                    if let Some(ow) = regs.get_mut(&owner) {
                        ow.borrows = ow.borrows.saturating_sub(1);
                    }
                }
            }
            "rs" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                let aid = s.args[0].as_i64().unwrap_or(0) as u32;
                if !arena_map.contains_key(&aid) {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ARENA_UNKNOWN",
                        vec![("arena".into(), aid as i64)],
                        format!("arena={}", aid),
                        "declared_arena".into(),
                        None,
                    ));
                } else {
                    let ep = arena_epoch.entry(aid).or_insert(0);
                    *ep = ep.saturating_add(1);
                    arena_used.insert(aid, 0);
                    reset_line_info.insert(aid, (s.span.line, s.span.raw_line.clone()));
                }
            }
            "rw" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let ptr = s.args[1].as_i64().unwrap_or(0) as u32;
                let idx = s.args[2].as_i64().unwrap_or(-1);
                let prev_len = diags.len();
                if let Some(info) = check_reg_live(ptr, s, &regs, &arena_epoch, &mut diags) {
                    if let Some(len) = info.len {
                        if idx < 0 || idx as usize >= len {
                            let safe_idx = len.saturating_sub(1);
                            diags.push(diag_err(
                                file,
                                s,
                                "E_ARENA_OOB",
                                vec![("reg".into(), ptr as i64), ("idx".into(), idx)],
                                format!("idx={} len={}", idx, len),
                                format!("0..{}", len.saturating_sub(1)),
                                Some(Patch {
                                    kind: "replace_line".into(),
                                    line: s.span.line,
                                    old: s.span.raw_line.clone(),
                                    new: format!("rw {} {} {}", dst, ptr, safe_idx),
                                    why: "clamp static index into valid allocation range".into(),
                                }),
                            ));
                        }
                    }
                    regs.insert(
                        dst,
                        RegInfo {
                            ty: Ty::F32,
                            arena_id: None,
                            epoch: 0,
                            len: None,
                            state: RegState::Live,
                            borrows: 0,
                            borrow_of: None,
                            def_line: s.span.line,
                            def_raw: s.span.raw_line.clone(),
                            def_op: "rw".into(),
                        },
                    );
                } else if diags.len() > prev_len {
                    // Upgrade E_USE_AFTER_MOVE patch with exact line text
                    if let Some((mv_ln, mv_raw, mv_dst)) = moved_line_info.get(&ptr) {
                        if let Some(last) = diags.last_mut() {
                            if last.err == "E_USE_AFTER_MOVE" {
                                last.patch = Some(Patch {
                                    kind: "replace_line".into(),
                                    line: *mv_ln,
                                    old: mv_raw.clone(),
                                    new: format!("cp {} {}", mv_dst, ptr),
                                    why: format!("replace move with copy so reg {} remains live", ptr),
                                });
                            }
                        }
                    }
                }
            }
            "wr" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let ptr = s.args[0].as_i64().unwrap_or(0) as u32;
                let idx = s.args[1].as_i64().unwrap_or(-1);
                let val = s.args[2].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(val, s, &regs, &arena_epoch, &mut diags);
                if let Some(info) = check_reg_live(ptr, s, &regs, &arena_epoch, &mut diags) {
                    if info.borrows > 0 || info.borrow_of.is_some() {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ALIAS_MUT",
                            vec![("reg".into(), ptr as i64)],
                            "write_while_borrowed".into(),
                            "exclusive_mutable_handle".into(),
                            Some(Patch {
                                kind: "delete_line".into(),
                                line: s.span.line,
                                old: s.span.raw_line.clone(),
                                new: "".into(),
                                why: "cannot mutate handle while immutable borrow is active".into(),
                            }),
                        ));
                    }
                    if let Some(len) = info.len {
                        if idx < 0 || idx as usize >= len {
                            let safe_idx = len.saturating_sub(1);
                            diags.push(diag_err(
                                file,
                                s,
                                "E_ARENA_OOB",
                                vec![("reg".into(), ptr as i64), ("idx".into(), idx)],
                                format!("idx={} len={}", idx, len),
                                format!("0..{}", len.saturating_sub(1)),
                                Some(Patch {
                                    kind: "replace_line".into(),
                                    line: s.span.line,
                                    old: s.span.raw_line.clone(),
                                    new: format!("wr {} {} {}", ptr, safe_idx, val),
                                    why: "clamp static index into valid allocation range".into(),
                                }),
                            ));
                        }
                    }
                }
            }
            "k" => {
                if let Some(d) = check_arity(file, s, 3, 6) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let ty = match s.args[1].as_str_like().and_then(Ty::from_code) {
                    Some(t) => t,
                    None => {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_TYPE_MISMATCH",
                            vec![("reg".into(), dst as i64)],
                            format!("{:?}", s.args[1]),
                            "type_code".into(),
                            None,
                        ));
                        continue;
                    }
                };
                // Check for NaN literal floats
                for a in &s.args[2..] {
                    if let Atom::Float(v) = a {
                        if !v.is_finite() {
                            diags.push(diag_err(
                                file,
                                s,
                                "E_SHADER_PARAM",
                                vec![("reg".into(), dst as i64)],
                                format!("{}", v),
                                "finite_float".into(),
                                Some(Patch {
                                    kind: "replace_line".into(),
                                    line: s.span.line,
                                    old: s.span.raw_line.clone(),
                                    new: format!("k {} {} 0.0", dst, ty.code()),
                                    why: "replace non-finite constant with 0.0".into(),
                                }),
                            ));
                        }
                    }
                }
                let want_imms = match ty {
                    Ty::Vec2 => 2,
                    Ty::Vec3 => 3,
                    Ty::Vec4 => 4,
                    _ => 1,
                };
                if s.args.len() - 2 != want_imms {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ARITY",
                        vec![("reg".into(), dst as i64)],
                        format!("imms={}", s.args.len() - 2),
                        format!("imms={}", want_imms),
                        None,
                    ));
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "k".into(),
                    },
                );
            }
            "add" | "sub" | "mul" | "div" | "mod" | "min" | "max" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let a = s.args[1].as_i64().unwrap_or(0) as u32;
                let b = s.args[2].as_i64().unwrap_or(0) as u32;
                let ia = check_reg_live(a, s, &regs, &arena_epoch, &mut diags);
                let ib = check_reg_live(b, s, &regs, &arena_epoch, &mut diags);
                if let (Some(ia), Some(ib)) = (ia, ib) {
                    if ia.ty != ib.ty {
                        let patch = if ib.def_op == "k" && ia.ty == Ty::F32 && ib.ty == Ty::I32 {
                            Some(Patch {
                                kind: "replace_line".into(),
                                line: ib.def_line,
                                old: ib.def_raw.clone(),
                                new: ib.def_raw.replacen(" i ", " f ", 1),
                                why: format!("promote constant reg {} to f32 to match reg {}", b, a),
                            })
                        } else if ia.def_op == "k" && ia.ty == Ty::I32 && ib.ty == Ty::F32 {
                            Some(Patch {
                                kind: "replace_line".into(),
                                line: ia.def_line,
                                old: ia.def_raw.clone(),
                                new: ia.def_raw.replacen(" i ", " f ", 1),
                                why: format!("promote constant reg {} to f32 to match reg {}", a, b),
                            })
                        } else {
                            None
                        };
                        diags.push(diag_err(
                            file,
                            s,
                            "E_TYPE_MISMATCH",
                            vec![("lhs".into(), a as i64), ("rhs".into(), b as i64)],
                            format!("{},{}", ia.ty.code(), ib.ty.code()),
                            format!("{},{}", ia.ty.code(), ia.ty.code()),
                            patch,
                        ));
                    }
                    regs.insert(
                        dst,
                        RegInfo {
                            ty: ia.ty,
                            arena_id: None,
                            epoch: 0,
                            len: None,
                            state: RegState::Live,
                            borrows: 0,
                            borrow_of: None,
                            def_line: s.span.line,
                            def_raw: s.span.raw_line.clone(),
                            def_op: s.op.clone(),
                        },
                    );
                }
            }
            "fma" | "cl" | "lrp" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let a = s.args[1].as_i64().unwrap_or(0) as u32;
                let b = s.args[2].as_i64().unwrap_or(0) as u32;
                let c = s.args[3].as_i64().unwrap_or(0) as u32;
                let ia = check_reg_live(a, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(b, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(c, s, &regs, &arena_epoch, &mut diags);
                let ty = ia.map(|x| x.ty).unwrap_or(Ty::F32);
                regs.insert(
                    dst,
                    RegInfo {
                        ty,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "sin" | "cos" | "sq" | "ab" | "fl" | "nrm" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let a = s.args[1].as_i64().unwrap_or(0) as u32;
                let ty = check_reg_live(a, s, &regs, &arena_epoch, &mut diags)
                    .map(|x| x.ty)
                    .unwrap_or(Ty::F32);
                regs.insert(
                    dst,
                    RegInfo {
                        ty,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "dot" | "crs" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let a = s.args[1].as_i64().unwrap_or(0) as u32;
                let b = s.args[2].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(a, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(b, s, &regs, &arena_epoch, &mut diags);
                let ty = if s.op == "dot" { Ty::F32 } else { Ty::Vec3 };
                regs.insert(
                    dst,
                    RegInfo {
                        ty,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "eq" | "ne" | "lt" | "le" | "gt" | "ge" | "and" | "or" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let a = s.args[1].as_i64().unwrap_or(0) as u32;
                let b = s.args[2].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(a, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(b, s, &regs, &arena_epoch, &mut diags);
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::Bool,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "not" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let a = s.args[1].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(a, s, &regs, &arena_epoch, &mut diags);
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::Bool,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "pk" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                for i in 1..4 {
                    let _ = check_reg_live(s.args[i].as_i64().unwrap_or(0) as u32, s, &regs, &arena_epoch, &mut diags);
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::Vec3,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "pk4" => {
                if let Some(d) = check_arity(file, s, 5, 5) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                for i in 1..5 {
                    let _ = check_reg_live(s.args[i].as_i64().unwrap_or(0) as u32, s, &regs, &arena_epoch, &mut diags);
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::Vec4,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "up" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let vr = s.args[1].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(vr, s, &regs, &arena_epoch, &mut diags);
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::F32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "tm" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::Tensor,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "tr" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::F32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "L" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                }
            }
            "J" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                if let Some(lbl) = s.args[0].as_i64() {
                    fn_jumps.push((lbl as u32, s.clone()));
                }
            }
            "B" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let cond = s.args[0].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(cond, s, &regs, &arena_epoch, &mut diags);
                if let Some(t) = s.args[1].as_i64() {
                    fn_jumps.push((t as u32, s.clone()));
                }
                if let Some(e) = s.args[2].as_i64() {
                    fn_jumps.push((e as u32, s.clone()));
                }
            }
            "lp" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let idx = s.args[0].as_i64().unwrap_or(0) as u32;
                let cnt = s.args[1].as_i64().unwrap_or(0) as u32;
                let cnt_ty = check_reg_live(cnt, s, &regs, &arena_epoch, &mut diags)
                    .map(|r| r.ty)
                    .unwrap_or(Ty::I32);
                regs.insert(
                    idx,
                    RegInfo {
                        ty: cnt_ty,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "lp".into(),
                    },
                );
                loop_depth += 1;
            }
            "nl" => {
                if loop_depth == 0 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_SYNTAX",
                        vec![],
                        "stray_nl".into(),
                        "matching_lp".into(),
                        Some(Patch {
                            kind: "delete_line".into(),
                            line: s.span.line,
                            old: "nl".into(),
                            new: "".into(),
                            why: "remove unmatched loop terminator".into(),
                        }),
                    ));
                } else {
                    loop_depth -= 1;
                }
            }
            "C" => {
                if let Some(d) = check_arity(file, s, 3, 20) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let fid = s.args[1].as_i64().unwrap_or(0) as u32;
                let argc_i = s.args[2].as_i64().unwrap_or(-1);
                if let Some((ret, params)) = fn_sigs.get(&fid) {
                    if argc_i < 0 || (argc_i as usize) != params.len() || (argc_i as usize) != s.args.len() - 3 {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ARITY",
                            vec![("fn".into(), fid as i64)],
                            format!("argc={}", argc_i),
                            format!("argc={}", params.len()),
                            None,
                        ));
                    } else {
                        let argc = argc_i as usize;
                        for i in 0..argc {
                            let ar = s.args[3 + i].as_i64().unwrap_or(0) as u32;
                            if let Some(ai) = check_reg_live(ar, s, &regs, &arena_epoch, &mut diags) {
                                if ai.ty != params[i] {
                                    diags.push(diag_err(
                                        file,
                                        s,
                                        "E_TYPE_MISMATCH",
                                        vec![("fn".into(), fid as i64), ("arg".into(), i as i64)],
                                        ai.ty.code().into(),
                                        params[i].code().into(),
                                        None,
                                    ));
                                }
                            }
                        }
                    }
                    regs.insert(
                        dst,
                        RegInfo {
                            ty: *ret,
                            arena_id: None,
                            epoch: 0,
                            len: None,
                            state: RegState::Live,
                            borrows: 0,
                            borrow_of: None,
                            def_line: s.span.line,
                            def_raw: s.span.raw_line.clone(),
                            def_op: "C".into(),
                        },
                    );
                } else {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_UNKNOWN_FN",
                        vec![("fn".into(), fid as i64)],
                        format!("fn={}", fid),
                        "declared_fn".into(),
                        None,
                    ));
                }
            }
            "R" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                let r = s.args[0].as_i64().unwrap_or(0) as u32;
                if let Some(info) = check_reg_live(r, s, &regs, &arena_epoch, &mut diags) {
                    if let Some(ref f) = in_fn {
                        if f.ret != Ty::Void && info.ty != f.ret {
                            diags.push(diag_err(
                                file,
                                s,
                                "E_TYPE_MISMATCH",
                                vec![("fn".into(), f.id as i64), ("reg".into(), r as i64)],
                                info.ty.code().into(),
                                f.ret.code().into(),
                                None,
                            ));
                        }
                    }
                }
            }
            "rv" => {}
            "et" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                fixed_hz = s.args[0].as_i64().unwrap_or(60).clamp(1, 480) as u32;
            }
            "es" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let tid = s.args[1].as_i64().unwrap_or(0) as u32;
                if !ecs_tables.iter().any(|t| t.id == tid) {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ECS_UNKNOWN",
                        vec![("table".into(), tid as i64)],
                        format!("table={}", tid),
                        "declared_table".into(),
                        None,
                    ));
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::U32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "es".into(),
                    },
                );
            }
            "ef" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                    continue;
                }
                let tid = s.args[0].as_i64().unwrap_or(0) as u32;
                let cnt = s.args[1].as_i64().unwrap_or(0);
                if let Some(t) = ecs_tables.iter().find(|t| t.id == tid) {
                    if cnt < 0 || cnt as usize > t.cap {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ARENA_OOB",
                            vec![("table".into(), tid as i64)],
                            format!("spawn={}", cnt),
                            format!("0..{}", t.cap),
                            Some(Patch {
                                kind: "replace_line".into(),
                                line: s.span.line,
                                old: s.span.raw_line.clone(),
                                new: format!(
                                    "ef {} {} {} {}",
                                    tid,
                                    t.cap,
                                    s.args[2].as_i64().unwrap_or(1),
                                    s.args[3].as_i64().unwrap_or(0)
                                ),
                                why: "clamp batch spawn count to ECS table capacity".into(),
                            }),
                        ));
                    }
                } else {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ECS_UNKNOWN",
                        vec![("table".into(), tid as i64)],
                        format!("table={}", tid),
                        "declared_table".into(),
                        None,
                    ));
                }
            }
            "ep" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                    continue;
                }
                let tid = s.args[0].as_i64().unwrap_or(0) as u32;
                let eid = s.args[1].as_i64().unwrap_or(0) as u32;
                let col_ch = s.args[2].as_str_like().and_then(|c| c.chars().next()).unwrap_or('?');
                let vr = s.args[3].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(eid, s, &regs, &arena_epoch, &mut diags);
                let vinfo = check_reg_live(vr, s, &regs, &arena_epoch, &mut diags);
                if let Some(t) = ecs_tables.iter().find(|t| t.id == tid) {
                    if !t.cols.contains(&col_ch) {
                        let new_cols: Vec<String> = t.cols.iter().chain(std::iter::once(&col_ch)).map(|c| c.to_string()).collect();
                        let patch = if t.cols.len() < 16 && col_type(col_ch).is_some() {
                            Some(Patch {
                                kind: "replace_line".into(),
                                line: t.line,
                                old: format!(
                                    "E {} {} {} {} {}",
                                    t.id,
                                    t.cap,
                                    t.arena_id,
                                    t.cols.len(),
                                    t.cols.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" ")
                                ),
                                new: format!(
                                    "E {} {} {} {} {}",
                                    t.id,
                                    t.cap,
                                    t.arena_id,
                                    new_cols.len(),
                                    new_cols.join(" ")
                                ),
                                why: format!("add missing column {} to ECS table {}", col_ch, tid),
                            })
                        } else {
                            None
                        };
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ECS_COL",
                            vec![("table".into(), tid as i64)],
                            format!("col={}", col_ch),
                            format!("one of {:?}", t.cols),
                            patch,
                        ));
                    } else if let (Some(vi), Some(want)) = (vinfo, col_type(col_ch)) {
                        if vi.ty != want {
                            diags.push(diag_err(
                                file,
                                s,
                                "E_TYPE_MISMATCH",
                                vec![("table".into(), tid as i64), ("reg".into(), vr as i64)],
                                vi.ty.code().into(),
                                want.code().into(),
                                None,
                            ));
                        }
                    }
                } else {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ECS_UNKNOWN",
                        vec![("table".into(), tid as i64)],
                        format!("table={}", tid),
                        "declared_table".into(),
                        None,
                    ));
                }
            }
            "eg" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let tid = s.args[1].as_i64().unwrap_or(0) as u32;
                let eid = s.args[2].as_i64().unwrap_or(0) as u32;
                let col_ch = s.args[3].as_str_like().and_then(|c| c.chars().next()).unwrap_or('?');
                let _ = check_reg_live(eid, s, &regs, &arena_epoch, &mut diags);
                let ty = col_type(col_ch).unwrap_or(Ty::F32);
                if let Some(t) = ecs_tables.iter().find(|t| t.id == tid) {
                    if !t.cols.contains(&col_ch) {
                        diags.push(diag_err(
                            file,
                            s,
                            "E_ECS_COL",
                            vec![("table".into(), tid as i64)],
                            format!("col={}", col_ch),
                            format!("one of {:?}", t.cols),
                            None,
                        ));
                    }
                } else {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ECS_UNKNOWN",
                        vec![("table".into(), tid as i64)],
                        format!("table={}", tid),
                        "declared_table".into(),
                        None,
                    ));
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "eg".into(),
                    },
                );
            }
            "eb" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let tid = s.args[0].as_i64().unwrap_or(0) as u32;
                let dt_reg = s.args[2].as_i64().unwrap_or(0) as u32;
                if !ecs_tables.iter().any(|t| t.id == tid) {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ECS_UNKNOWN",
                        vec![("table".into(), tid as i64)],
                        format!("table={}", tid),
                        "declared_table".into(),
                        None,
                    ));
                }
                let _ = check_reg_live(dt_reg, s, &regs, &arena_epoch, &mut diags);
            }
            "ek" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let tid = s.args[0].as_i64().unwrap_or(0) as u32;
                let eid = s.args[1].as_i64().unwrap_or(0) as u32;
                if !ecs_tables.iter().any(|t| t.id == tid) {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ECS_UNKNOWN",
                        vec![("table".into(), tid as i64)],
                        format!("table={}", tid),
                        "declared_table".into(),
                        None,
                    ));
                }
                let _ = check_reg_live(eid, s, &regs, &arena_epoch, &mut diags);
            }
            "ec" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let tid = s.args[1].as_i64().unwrap_or(0) as u32;
                if !ecs_tables.iter().any(|t| t.id == tid) {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ECS_UNKNOWN",
                        vec![("table".into(), tid as i64)],
                        format!("table={}", tid),
                        "declared_table".into(),
                        None,
                    ));
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::U32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "ec".into(),
                    },
                );
            }
            "G" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                    continue;
                }
                gpu = Some((
                    s.args[0].as_i64().unwrap_or(0) as u8,
                    s.args[1].as_i64().unwrap_or(160).max(16) as u32,
                    s.args[2].as_i64().unwrap_or(90).max(16) as u32,
                    s.args[3].as_i64().unwrap_or(0) as u32,
                ));
            }
            "gm" => {
                if let Some(d) = check_arity(file, s, 6, 6) {
                    diags.push(d);
                    continue;
                }
                let mid = s.args[0].as_i64().unwrap_or(0) as u32;
                let kind = s.args[1].as_i64().unwrap_or(0) as u8;
                let aid = s.args[2].as_i64().unwrap_or(0) as u32;
                if !arena_map.contains_key(&aid) {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_ARENA_UNKNOWN",
                        vec![("arena".into(), aid as i64), ("mesh".into(), mid as i64)],
                        format!("arena={}", aid),
                        "declared_arena".into(),
                        None,
                    ));
                }
                meshes.push(MeshDecl {
                    id: mid,
                    kind,
                    arena_id: aid,
                    p0: s.args[3].as_i64().unwrap_or(1) as i32,
                    p1: s.args[4].as_i64().unwrap_or(1) as i32,
                    p2: s.args[5].as_i64().unwrap_or(1) as i32,
                });
            }
            "gs" => {
                if let Some(d) = check_arity(file, s, 5, 5) {
                    diags.push(d);
                    continue;
                }
                let sid = s.args[0].as_i64().unwrap_or(0) as u32;
                let kind = s.args[1].as_i64().unwrap_or(0) as u8;
                let rough = s.args[2].as_i64().unwrap_or(50) as i32;
                let metal = s.args[3].as_i64().unwrap_or(0) as i32;
                let expos = s.args[4].as_i64().unwrap_or(100) as i32;
                if !(0..=100).contains(&rough) || !(0..=100).contains(&metal) || !(1..=1000).contains(&expos) {
                    let nr = rough.clamp(0, 100);
                    let nm = metal.clamp(0, 100);
                    let ne = expos.clamp(1, 1000);
                    diags.push(diag_err(
                        file,
                        s,
                        "E_SHADER_PARAM",
                        vec![("shader".into(), sid as i64)],
                        format!("rough={} metal={} exp={}", rough, metal, expos),
                        "rough=0..100 metal=0..100 exp=1..1000".into(),
                        Some(Patch {
                            kind: "replace_line".into(),
                            line: s.span.line,
                            old: s.span.raw_line.clone(),
                            new: format!("gs {} {} {} {} {}", sid, kind, nr, nm, ne),
                            why: "clamp PBR shader roughness/metallic/exposure to legal bounds".into(),
                        }),
                    ));
                }
                shaders.push(ShaderDecl {
                    id: sid,
                    kind,
                    roughness: rough.clamp(0, 100),
                    metallic: metal.clamp(0, 100),
                    exposure: expos.clamp(1, 1000),
                    line: s.span.line,
                });
            }
            "gl" => {
                if let Some(d) = check_arity(file, s, 6, 6) {
                    diags.push(d);
                    continue;
                }
                for i in 2..6 {
                    if let Some(v) = s.args[i].as_f64() {
                        if !v.is_finite() {
                            diags.push(diag_err(
                                file,
                                s,
                                "E_SHADER_PARAM",
                                vec![("light".into(), s.args[0].as_i64().unwrap_or(0))],
                                format!("arg{}={}", i, v),
                                "finite_float".into(),
                                None,
                            ));
                        }
                    }
                }
                lights.push(LightDecl {
                    id: s.args[0].as_i64().unwrap_or(0) as u32,
                    kind: s.args[1].as_i64().unwrap_or(0) as u8,
                    pos: [
                        s.args[2].as_f64().unwrap_or(0.0) as f32,
                        s.args[3].as_f64().unwrap_or(10.0) as f32,
                        s.args[4].as_f64().unwrap_or(0.0) as f32,
                    ],
                    intensity: s.args[5].as_f64().unwrap_or(1.0) as f32,
                });
            }
            "gc" => {
                if let Some(d) = check_arity(file, s, 9, 9) {
                    diags.push(d);
                    continue;
                }
                for i in 0..9 {
                    if let Some(v) = s.args[i].as_f64() {
                        if !v.is_finite() {
                            diags.push(diag_err(
                                file,
                                s,
                                "E_SHADER_PARAM",
                                vec![],
                                format!("arg{}={}", i, v),
                                "finite_float".into(),
                                None,
                            ));
                        }
                    }
                }
                camera = Some((
                    [
                        s.args[0].as_f64().unwrap_or(0.0) as f32,
                        s.args[1].as_f64().unwrap_or(10.0) as f32,
                        s.args[2].as_f64().unwrap_or(20.0) as f32,
                    ],
                    [
                        s.args[3].as_f64().unwrap_or(0.0) as f32,
                        s.args[4].as_f64().unwrap_or(0.0) as f32,
                        s.args[5].as_f64().unwrap_or(0.0) as f32,
                    ],
                    s.args[6].as_f64().unwrap_or(60.0) as f32,
                    s.args[7].as_f64().unwrap_or(0.1) as f32,
                    s.args[8].as_f64().unwrap_or(500.0) as f32,
                ));
            }
            "gi" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                batches.push((
                    s.args[0].as_i64().unwrap_or(0) as u32,
                    s.args[1].as_i64().unwrap_or(0) as u32,
                    s.args[2].as_i64().unwrap_or(0) as u32,
                ));
            }
            "gd" => {
                if let Some(d) = check_arity(file, s, 5, 5) {
                    diags.push(d);
                    continue;
                }
                let sd = StreamDecl {
                    arena_id: s.args[0].as_i64().unwrap_or(0) as u32,
                    chunk_size: s.args[1].as_i64().unwrap_or(64) as i32,
                    grid_r: s.args[2].as_i64().unwrap_or(2) as i32,
                    lod_levels: s.args[3].as_i64().unwrap_or(3) as i32,
                    vram_mb: s.args[4].as_i64().unwrap_or(64) as i32,
                };
                if sd.chunk_size <= 0 || sd.grid_r < 0 || sd.lod_levels <= 0 || sd.vram_mb <= 0 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_VRAM_BUDGET",
                        vec![("arena".into(), sd.arena_id as i64)],
                        format!(
                            "chunk={} grid_r={} lod={} vram_mb={}",
                            sd.chunk_size, sd.grid_r, sd.lod_levels, sd.vram_mb
                        ),
                        "chunk>0 grid_r>=0 lod>0 vram_mb>0".into(),
                        None,
                    ));
                }
                let est = sd.estimate_vram_mb();
                let budget = sd.vram_mb as f64;
                if sd.vram_mb > 0 && est > budget {
                    let needed = est.ceil().min(i32::MAX as f64) as i32;
                    diags.push(diag_err(
                        file,
                        s,
                        "E_VRAM_BUDGET",
                        vec![("arena".into(), sd.arena_id as i64)],
                        format!("est_vram_mb={:.2}", est),
                        format!("vram_mb<={}", sd.vram_mb),
                        Some(Patch {
                            kind: "replace_line".into(),
                            line: s.span.line,
                            old: s.span.raw_line.clone(),
                            new: format!(
                                "gd {} {} {} {} {}",
                                sd.arena_id, sd.chunk_size, sd.grid_r, sd.lod_levels, needed
                            ),
                            why: "raise streaming VRAM budget ceiling to cover LOD rings".into(),
                        }),
                    ));
                }
                stream = Some(sd);
            }
            "gu" | "gb" | "gp" | "go" => {
                let (min, max) = match s.op.as_str() {
                    "gu" => (3, 3),
                    "gb" => (1, 1),
                    _ => (2, 2),
                };
                if let Some(d) = check_arity(file, s, min, max) {
                    diags.push(d);
                }
            }
            "gn" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let tr = s.args[1].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(tr, s, &regs, &arena_epoch, &mut diags);
            }
            "gr" => {
                if let Some(d) = check_arity(file, s, 8, 8) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::F32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "gr".into(),
                    },
                );
            }
            "ga" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                }
            }
            "gx" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::F32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "gx".into(),
                    },
                );
            }
            "gw" => {
                if let Some(d) = check_arity(file, s, 4, 4) {
                    diags.push(d);
                    continue;
                }
                for i in 1..4 {
                    if let Some(v) = s.args[i].as_f64() {
                        if !v.is_finite() {
                            diags.push(diag_err(
                                file,
                                s,
                                "E_SHADER_PARAM",
                                vec![("shader".into(), s.args[0].as_i64().unwrap_or(0))],
                                format!("coord={}", v),
                                "finite_float".into(),
                                None,
                            ));
                        }
                    }
                }
            }
            "vs" | "ve" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                }
            }
            "vi" | "vm" | "vf" | "vc" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::U32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "vd" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::F32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "vd".into(),
                    },
                );
            }
            "ow" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let flags = s.args[2].as_i64().unwrap_or(0) as u32;
                let need = caps::WINDOW | if (flags & 16) != 0 { caps::OVERLAY } else { 0 };
                if (cap_mask & need) != need {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_CAP_DENIED",
                        vec![("need_cap".into(), need as i64)],
                        format!("caps={}", cap_mask),
                        format!("caps&{}=={}", need, need),
                        Some(cap_patch(&cap_line, cap_mask, need, s.span.line, "ow")),
                    ));
                }
            }
            "oc" => {
                if let Some(d) = check_arity(file, s, 5, 5) {
                    diags.push(d);
                    continue;
                }
                if (cap_mask & caps::OVERLAY) == 0 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_CAP_DENIED",
                        vec![("need_cap".into(), caps::OVERLAY as i64)],
                        format!("caps={}", cap_mask),
                        format!("caps&{}!=0", caps::OVERLAY),
                        Some(cap_patch(&cap_line, cap_mask, caps::OVERLAY, s.span.line, "oc")),
                    ));
                }
            }
            "oi" | "om" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                if (cap_mask & caps::IPC) == 0 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_CAP_DENIED",
                        vec![("need_cap".into(), caps::IPC as i64)],
                        format!("caps={}", cap_mask),
                        format!("caps&{}!=0", caps::IPC),
                        Some(cap_patch(&cap_line, cap_mask, caps::IPC, s.span.line, &s.op)),
                    ));
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::Bool,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "op" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                if (cap_mask & caps::IPC) == 0 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_CAP_DENIED",
                        vec![("need_cap".into(), caps::IPC as i64)],
                        format!("caps={}", cap_mask),
                        format!("caps&{}!=0", caps::IPC),
                        Some(cap_patch(&cap_line, cap_mask, caps::IPC, s.span.line, "op")),
                    ));
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::U32,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "op".into(),
                    },
                );
            }
            "ox" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                if (cap_mask & caps::INPUT_INJECT) == 0 {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_CAP_DENIED",
                        vec![("need_cap".into(), caps::INPUT_INJECT as i64)],
                        format!("caps={}", cap_mask),
                        format!("caps&{}!=0", caps::INPUT_INJECT),
                        Some(cap_patch(&cap_line, cap_mask, caps::INPUT_INJECT, s.span.line, "ox")),
                    ));
                }
            }
            "fc" => {
                if let Some(d) = check_arity(file, s, 3, 20) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let fid = s.args[1].as_i64().unwrap_or(0) as u32;
                let ret = ffi_sigs.get(&fid).map(|x| x.0).unwrap_or(Ty::Void);
                if !ffi_sigs.contains_key(&fid) {
                    diags.push(diag_err(
                        file,
                        s,
                        "E_UNKNOWN_FN",
                        vec![("ffi".into(), fid as i64)],
                        format!("ffi={}", fid),
                        "declared_F".into(),
                        None,
                    ));
                }
                regs.insert(
                    dst,
                    RegInfo {
                        ty: ret,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "fc".into(),
                    },
                );
            }
            "fw" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                ffi_exports.push((
                    s.args[0].as_i64().unwrap_or(0) as u32,
                    s.args[1].as_i64().unwrap_or(0) as u32,
                ));
            }
            // --- Facet++ v0.2: Bitwise / dynamic array / structured control / print ---
            "shl" | "shr" | "xor" | "ban" | "bor" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let a = s.args[1].as_i64().unwrap_or(0) as u32;
                let b = s.args[2].as_i64().unwrap_or(0) as u32;
                let ia = check_reg_live(a, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(b, s, &regs, &arena_epoch, &mut diags);
                let ty = ia.map(|x| x.ty).unwrap_or(Ty::I64);
                regs.insert(
                    dst,
                    RegInfo {
                        ty,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "ic" | "dc" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let a = s.args[1].as_i64().unwrap_or(0) as u32;
                let ty = check_reg_live(a, s, &regs, &arena_epoch, &mut diags)
                    .map(|x| x.ty)
                    .unwrap_or(Ty::I64);
                regs.insert(
                    dst,
                    RegInfo {
                        ty,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: s.op.clone(),
                    },
                );
            }
            "lr" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                let ptr = s.args[1].as_i64().unwrap_or(0) as u32;
                let idx_r = s.args[2].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(ptr, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(idx_r, s, &regs, &arena_epoch, &mut diags);
                regs.insert(
                    dst,
                    RegInfo {
                        ty: Ty::I64,
                        arena_id: None,
                        epoch: 0,
                        len: None,
                        state: RegState::Live,
                        borrows: 0,
                        borrow_of: None,
                        def_line: s.span.line,
                        def_raw: s.span.raw_line.clone(),
                        def_op: "lr".into(),
                    },
                );
            }
            "lw" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let ptr = s.args[0].as_i64().unwrap_or(0) as u32;
                let idx_r = s.args[1].as_i64().unwrap_or(0) as u32;
                let val_r = s.args[2].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(ptr, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(idx_r, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(val_r, s, &regs, &arena_epoch, &mut diags);
            }
            "sw" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                    continue;
                }
                let ptr = s.args[0].as_i64().unwrap_or(0) as u32;
                let ia = s.args[1].as_i64().unwrap_or(0) as u32;
                let ib = s.args[2].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(ptr, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(ia, s, &regs, &arena_epoch, &mut diags);
                let _ = check_reg_live(ib, s, &regs, &arena_epoch, &mut diags);
            }
            "wl" | "if" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                let cond = s.args[0].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(cond, s, &regs, &arena_epoch, &mut diags);
            }
            "nw" | "en" => {}
            "pr" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                let r = s.args[0].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(r, s, &regs, &arena_epoch, &mut diags);
            }
            // --- Facet++ v0.2: 2D Vector Drawing ---
            "cv" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                }
            }
            "el" => {
                if let Some(d) = check_arity(file, s, 7, 7) {
                    diags.push(d);
                }
            }
            "rc" => {
                if let Some(d) = check_arity(file, s, 8, 8) {
                    diags.push(d);
                }
            }
            "ln" => {
                if let Some(d) = check_arity(file, s, 6, 6) {
                    diags.push(d);
                }
            }
            "bz" => {
                if let Some(d) = check_arity(file, s, 9, 9) {
                    diags.push(d);
                }
            }
            "pg" => {
                if let Some(d) = check_arity(file, s, 6, 64) {
                    diags.push(d);
                }
            }
            // --- Facet++ v0.5: Extended 2D Vector HUD / Gauge / Typography Primitives ---
            "ar" => {
                if let Some(d) = check_arity(file, s, 7, 7) {
                    diags.push(d);
                }
            }
            "tx" | "lg" => {
                if let Some(d) = check_arity(file, s, 6, 6) {
                    diags.push(d);
                }
            }
            "sv" | "xb" | "xg" | "xu" | "xe" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                }
            }
            "ex" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                }
            }
            // --- Facet++ v0.3: 3D Video Timeline / Cycles Rendering / Scripting I/O ---
            "kf" => {
                if let Some(d) = check_arity(file, s, 8, 8) {
                    diags.push(d);
                }
            }
            "an" => {
                if let Some(d) = check_arity(file, s, 6, 6) {
                    diags.push(d);
                }
            }
            "rt" | "au" => {
                if let Some(d) = check_arity(file, s, 3, 3) {
                    diags.push(d);
                }
            }
            "ps" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                }
            }
            "pi" | "pf" => {
                if let Some(d) = check_arity(file, s, 1, 1) {
                    diags.push(d);
                    continue;
                }
                let r = s.args[0].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(r, s, &regs, &arena_epoch, &mut diags);
            }
            "io" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                let dst = s.args[0].as_i64().unwrap_or(0) as u32;
                if (cap_mask & caps::FS_RO) == 0 {
                    diags.push(diag_err(
                        file, s, "E_CAP_DENIED",
                        vec![("need_cap".into(), caps::FS_RO as i64)],
                        format!("caps={}", cap_mask),
                        format!("caps&{}!=0", caps::FS_RO),
                        Some(cap_patch(&cap_line, cap_mask, caps::FS_RO, s.span.line, "io")),
                    ));
                }
                regs.insert(dst, RegInfo {
                    ty: Ty::I64, arena_id: None, epoch: 0, len: None,
                    state: RegState::Live, borrows: 0, borrow_of: None,
                    def_line: s.span.line, def_raw: s.span.raw_line.clone(), def_op: "io".into(),
                });
            }
            "iw" => {
                if let Some(d) = check_arity(file, s, 2, 2) {
                    diags.push(d);
                    continue;
                }
                if (cap_mask & caps::FS_RW) == 0 {
                    diags.push(diag_err(
                        file, s, "E_CAP_DENIED",
                        vec![("need_cap".into(), caps::FS_RW as i64)],
                        format!("caps={}", cap_mask),
                        format!("caps&{}!=0", caps::FS_RW),
                        Some(cap_patch(&cap_line, cap_mask, caps::FS_RW, s.span.line, "iw")),
                    ));
                }
                let vr = s.args[1].as_i64().unwrap_or(0) as u32;
                let _ = check_reg_live(vr, s, &regs, &arena_epoch, &mut diags);
            }
            other => {
                diags.push(diag_err(
                    file,
                    s,
                    "E_UNKNOWN_OP",
                    vec![],
                    format!("op={}", other),
                    "canonical_facetpp_opcode".into(),
                    None,
                ));
            }
        }
    }

    if !diags.is_empty() {
        return Err(diags);
    }

    Ok(Program {
        header,
        caps: cap_mask,
        cap_line,
        strings,
        arenas,
        ecs_tables,
        fixed_hz,
        gpu,
        meshes,
        shaders,
        lights,
        camera,
        stream,
        batches,
        ffi_imports,
        ffi_exports,
        fns,
        stmts,
    })
}

pub fn compile_source(file: &str, source: &str) -> Result<Program, Vec<Diagnostic>> {
    let stmts = crate::lexer_parser::parse_source(file, source)?;
    check_and_build(file, stmts)
}
