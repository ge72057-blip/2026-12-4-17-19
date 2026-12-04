//! zui_translator —— 把 translator-rs 包成最普通的 C 接口。
//!
//! 约定：
//! * 所有字符串都是 UTF-8、以 \0 结尾。
//! * 返回 *mut c_char 的函数，返回的是 JSON：{"ok":true,"data":...} 或 {"ok":false,"error":"..."}，
//!   调用方用完必须调用 zt_free_string 释放。
//! * 文字识别（zt_ocr_recognize）和"在图片上翻译"（zt_ocr_overlay_*）只在编译时带了 --features ocr 才存在。
//! * 下载由宿主（C#）自己做：zt_install_begin 给出每个文件的下载地址和落地路径，
//!   宿主下载好后逐个调用 zt_install_done，最后 zt_install_commit。

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use serde_json::{json, Value};
use translator::language_detect::detect_language;
use translator::{
    DownloadEncoding, DownloadTask, Feature, FsPackInstallChecker, Installation, LanguageCode,
    StageTarget, TranslatorSession,
};

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

fn set_error(msg: impl ToString) {
    if let Ok(mut g) = LAST_ERROR.lock() {
        *g = msg.to_string();
    }
}

fn cstr<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(p) }.to_str().ok()
}

fn into_c(s: String) -> *mut c_char {
    CString::new(s.replace('\0', ""))
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

fn reply(v: Value) -> *mut c_char {
    into_c(v.to_string())
}

fn ok(data: Value) -> *mut c_char {
    reply(json!({ "ok": true, "data": data }))
}

fn fail(msg: impl ToString) -> *mut c_char {
    reply(json!({ "ok": false, "error": msg.to_string() }))
}

fn guard<F: FnOnce() -> *mut c_char>(f: F) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| fail("内部错误（panic）"))
}

fn session<'a>(h: *mut TranslatorSession) -> Option<&'a TranslatorSession> {
    unsafe { h.as_ref() }
}

fn feature(n: i32) -> Option<Feature> {
    match n {
        0 => Some(Feature::Core),
        1 => Some(Feature::Dictionary),
        2 => Some(Feature::Tts),
        _ => None,
    }
}

// ---------------------------------------------------------------- 生命周期

/// 打开翻译会话。失败返回 NULL，原因用 zt_last_error 取。
/// bundled_json：随软件带的语言目录（安卓应用里的 index_v7.json）；
/// disk_json：可选，比内置更新的目录；base_dir：语言包安装目录。
#[no_mangle]
pub extern "C" fn zt_open(
    bundled_json: *const c_char,
    disk_json: *const c_char,
    base_dir: *const c_char,
) -> *mut TranslatorSession {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<TranslatorSession, String> {
        let bundled = cstr(bundled_json).ok_or("缺少内置语言目录")?;
        let base = cstr(base_dir).ok_or("缺少数据目录")?.to_string();
        let checker = FsPackInstallChecker::new(&base[..]);
        TranslatorSession::open(bundled, cstr(disk_json), base.clone(), &checker)
            .map_err(|e| e.message)
    }));
    match result {
        Ok(Ok(s)) => Box::into_raw(Box::new(s)),
        Ok(Err(e)) => {
            set_error(e);
            std::ptr::null_mut()
        }
        Err(_) => {
            set_error("内部错误（panic）");
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn zt_close(h: *mut TranslatorSession) {
    if !h.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(h)) }));
    }
}

#[no_mangle]
pub extern "C" fn zt_free_string(p: *mut c_char) {
    if !p.is_null() {
        unsafe { drop(CString::from_raw(p)) }
    }
}

#[no_mangle]
pub extern "C" fn zt_last_error() -> *mut c_char {
    let msg = LAST_ERROR.lock().map(|g| g.clone()).unwrap_or_default();
    into_c(msg)
}

#[no_mangle]
pub extern "C" fn zt_version() -> *mut c_char {
    into_c(env!("CARGO_PKG_VERSION").to_string())
}

// ---------------------------------------------------------------- 翻译

/// 语言列表：每种语言的名称、是否有核心包/词典、体积、是否已安装。
#[no_mangle]
pub extern "C" fn zt_languages(h: *mut TranslatorSession) -> *mut c_char {
    guard(|| {
        let Some(s) = session(h) else { return fail("无效句柄") };
        let rows: Vec<Value> = s
            .language_overview()
            .into_iter()
            .map(|o| {
                json!({
                    "code": o.language.code,
                    "name": o.language.display_name,
                    "short_name": o.language.short_display_name,
                    "from_english": o.availability.has_from_english,
                    "to_english": o.availability.has_to_english,
                    "core_size": o.core_size_bytes,
                    "core_installed": o.core_installed,
                    "dict_size": o.dictionary_size_bytes,
                    "dict_installed": o.dictionary_installed,
                    "tts_size": o.tts_size_bytes,
                })
            })
            .collect();
        ok(Value::Array(rows))
    })
}

#[no_mangle]
pub extern "C" fn zt_translate(
    h: *mut TranslatorSession,
    from: *const c_char,
    to: *const c_char,
    text: *const c_char,
) -> *mut c_char {
    guard(|| {
        let (Some(s), Some(f), Some(t), Some(x)) =
            (session(h), cstr(from), cstr(to), cstr(text))
        else {
            return fail("参数无效");
        };
        match s.translate_text(f, t, x) {
            Ok(r) => ok(json!(r)),
            Err(e) => fail(e.message),
        }
    })
}

/// fragments_json：字符串数组（每项是一段 HTML 片段），返回同样长度的译文数组。
#[no_mangle]
pub extern "C" fn zt_translate_html(
    h: *mut TranslatorSession,
    from: *const c_char,
    to: *const c_char,
    fragments_json: *const c_char,
) -> *mut c_char {
    guard(|| {
        let (Some(s), Some(f), Some(t), Some(j)) =
            (session(h), cstr(from), cstr(to), cstr(fragments_json))
        else {
            return fail("参数无效");
        };
        let frags: Vec<String> = match serde_json::from_str(j) {
            Ok(v) => v,
            Err(e) => return fail(e),
        };
        match s.translate_html_fragments(f, t, &frags) {
            Ok(r) => ok(json!(r)),
            Err(e) => fail(e.message),
        }
    })
}

/// 检测语言。hint 可为 NULL 或空串。检测不出时 data 为 null。
#[no_mangle]
pub extern "C" fn zt_detect(text: *const c_char, hint: *const c_char) -> *mut c_char {
    guard(|| {
        let Some(x) = cstr(text) else { return fail("参数无效") };
        let hint = cstr(hint).filter(|h| !h.is_empty()).map(LanguageCode::from);
        match detect_language(x, hint.as_ref()) {
            Some(d) => ok(json!({
                "language": d.language,
                "reliable": d.is_reliable,
                "confidence": d.confidence,
            })),
            None => ok(Value::Null),
        }
    })
}

#[no_mangle]
pub extern "C" fn zt_cancel(h: *mut TranslatorSession) {
    if let Some(s) = session(h) {
        s.cancel_ongoing_work();
    }
}

// ---------------------------------------------------------------- 语言包安装 / 删除

pub struct InstallHandle {
    inst: Installation,
    tasks: Vec<DownloadTask>,
}

/// feature_id：0=翻译核心包，1=词典，2=朗读。
/// 成功时 *out_install 得到安装句柄，data 里是 {total_size, tasks:[...]}。
#[no_mangle]
pub extern "C" fn zt_install_begin(
    h: *mut TranslatorSession,
    lang: *const c_char,
    feature_id: i32,
    out_install: *mut *mut InstallHandle,
) -> *mut c_char {
    guard(|| {
        if out_install.is_null() {
            return fail("参数无效");
        }
        unsafe { *out_install = std::ptr::null_mut() };
        let (Some(s), Some(code)) = (session(h), cstr(lang)) else {
            return fail("参数无效");
        };
        let Some(feat) = feature(feature_id) else {
            return fail("未知的功能类型");
        };
        let Some(plan) = s.plan_download(code, feat, None) else {
            return fail("没有需要安装的内容");
        };
        let total = plan.total_size;
        let tasks = plan.tasks.clone();
        let inst = match s.begin_install(plan) {
            Ok(i) => i,
            Err(e) => return fail(e),
        };
        let mut list = Vec::new();
        for (i, t) in tasks.iter().enumerate() {
            let target = match inst.stage_target(t) {
                Ok(x) => x,
                Err(e) => return fail(e),
            };
            let mut item = json!({
                "index": i,
                "pack_id": t.pack_id,
                "url": t.url,
                "size_bytes": t.size_bytes,
            });
            match target {
                StageTarget::File { path, encoding } => {
                    item["kind"] = json!("file");
                    item["path"] = json!(path);
                    item["encoding"] = json!(match encoding {
                        DownloadEncoding::Identity => "identity",
                        DownloadEncoding::Gzip => "gzip",
                    });
                }
                StageTarget::Zip { archive_path, unpack_dir } => {
                    item["kind"] = json!("zip");
                    item["path"] = json!(archive_path);
                    item["unpack_dir"] = json!(unpack_dir);
                }
            }
            list.push(item);
        }
        unsafe { *out_install = Box::into_raw(Box::new(InstallHandle { inst, tasks })) };
        ok(json!({ "total_size": total, "tasks": list }))
    })
}

/// 宿主把第 index 个任务下载并放好之后调用。
#[no_mangle]
pub extern "C" fn zt_install_done(inst: *mut InstallHandle, index: i32) -> *mut c_char {
    guard(|| {
        let Some(i) = (unsafe { inst.as_ref() }) else {
            return fail("无效的安装句柄");
        };
        let Some(task) = usize::try_from(index).ok().and_then(|n| i.tasks.get(n)) else {
            return fail("任务序号无效");
        };
        match i.inst.mark_staged(task) {
            Ok(()) => ok(Value::Null),
            Err(e) => fail(e),
        }
    })
}

/// 全部任务完成后提交：文件一起移动到位，之后才算"已安装"。
#[no_mangle]
pub extern "C" fn zt_install_commit(
    h: *mut TranslatorSession,
    inst: *mut InstallHandle,
) -> *mut c_char {
    guard(|| {
        let (Some(s), Some(i)) = (session(h), unsafe { inst.as_ref() }) else {
            return fail("参数无效");
        };
        match s.commit_install(&i.inst) {
            Ok(()) => ok(Value::Null),
            Err(e) => fail(e),
        }
    })
}

#[no_mangle]
pub extern "C" fn zt_install_free(inst: *mut InstallHandle) {
    if !inst.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(inst)) }));
    }
}

/// 清理上次中断留下的临时下载目录。
#[no_mangle]
pub extern "C" fn zt_install_cleanup(h: *mut TranslatorSession) -> *mut c_char {
    guard(|| {
        let Some(s) = session(h) else { return fail("无效句柄") };
        match s.discard_abandoned_installs() {
            Ok(()) => ok(Value::Null),
            Err(e) => fail(e),
        }
    })
}

#[no_mangle]
pub extern "C" fn zt_delete(
    h: *mut TranslatorSession,
    lang: *const c_char,
    feature_id: i32,
) -> *mut c_char {
    guard(|| {
        let (Some(s), Some(code)) = (session(h), cstr(lang)) else {
            return fail("参数无效");
        };
        let Some(feat) = feature(feature_id) else {
            return fail("未知的功能类型");
        };
        let plan = s.prepare_delete(code, feat);
        s.apply_delete_plan(&plan);
        ok(Value::Null)
    })
}

// ---------------------------------------------------------------- 词典（需要 --features dictionary）

/// 查词。lang 是词所属的语言。找不到时 data 为 null。
/// tag：1=只有该语言自己的释义，2=只有英文释义，3=两者都有（entries[0] 是本语言，entries[1] 是英文）。
#[cfg(feature = "dictionary")]
#[no_mangle]
pub extern "C" fn zt_lookup(
    h: *mut TranslatorSession,
    lang: *const c_char,
    word: *const c_char,
) -> *mut c_char {
    guard(|| {
        let (Some(sess), Some(code), Some(w)) = (session(h), cstr(lang), cstr(word)) else {
            return fail("参数无效");
        };
        match sess.lookup_dictionary(code, w) {
            Ok(Some(e)) => {
                let entries: Vec<Value> = e
                    .entries
                    .iter()
                    .map(|en| {
                        let senses: Vec<Value> = en
                            .senses
                            .iter()
                            .map(|sn| {
                                let glosses: Vec<Vec<String>> =
                                    sn.glosses.iter().map(|g| g.gloss_lines.clone()).collect();
                                json!({ "pos": sn.pos.to_string(), "glosses": glosses })
                            })
                            .collect();
                        json!({ "senses": senses })
                    })
                    .collect();
                ok(json!({
                    "word": e.word,
                    "tag": e.tag as u8,
                    "sounds": e.sounds,
                    "hyphenations": e.hyphenations,
                    "redirects": e.redirects,
                    "entries": entries,
                }))
            }
            Ok(None) => ok(Value::Null),
            Err(e) => fail(e.message),
        }
    })
}

// ---------------------------------------------------------------- 文字识别（需要 --features ocr）

/// 识别一张图片里的文字。
///
/// rgba / rgba_len：图片像素，每个像素 4 个字节（R、G、B、A），按行从上到下排列，所以长度必须等于 width * height * 4。
/// source：图片里文字的语言代码；"auto" 或空串表示自动判断（需要装了对应的识别包）。
/// target：翻译成什么语言。引擎的识别流程会顺带翻译一遍，这里需要给一个已经能翻译到的目标语言；
///         调用方只取识别出的原文，不用译文（原文和目标语言相同时引擎不会翻译，原样返回）。
/// max_image_size：图片长边超过这个值会先缩小再识别（安卓版默认 1400）。
/// min_confidence：0～100，低于这个把握的文字行丢掉（安卓版默认 75）。
///
/// 成功时 data 是 {"source_code":"识别出的语言","text":"全部文字（块与块之间用换行）",
///   "blocks":[{"text":"...","left":..,"top":..,"right":..,"bottom":..}]}。
/// 图里没有文字时返回失败，error 是 "No text found in image..."。
#[cfg(feature = "ocr")]
#[no_mangle]
pub extern "C" fn zt_ocr_recognize(
    h: *mut TranslatorSession,
    rgba: *const u8,
    rgba_len: usize,
    width: u32,
    height: u32,
    max_image_size: u32,
    source: *const c_char,
    target: *const c_char,
    min_confidence: u32,
) -> *mut c_char {
    use translator::ocr::OcrSourceSelection;
    use translator::settings::BackgroundMode;

    guard(|| {
        let (Some(s), Some(t)) = (session(h), cstr(target)) else {
            return fail("参数无效");
        };
        if rgba.is_null() || width == 0 || height == 0 {
            return fail("图片为空");
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if expected != Some(rgba_len) {
            return fail(format!(
                "图片像素长度不对：{width}x{height} 应为 {} 字节，实际 {rgba_len}",
                (width as u64) * (height as u64) * 4
            ));
        }
        let pixels = unsafe { std::slice::from_raw_parts(rgba, rgba_len) };

        let selection = match cstr(source).filter(|x| !x.is_empty() && *x != "auto") {
            Some(code) => OcrSourceSelection::specific(code),
            None => OcrSourceSelection::auto(),
        };

        match s.translate_image_rgba(
            pixels,
            width,
            height,
            max_image_size,
            selection,
            t,
            min_confidence,
            None,
            BackgroundMode::AutoDetect,
            None,
        ) {
            Ok(r) => {
                let blocks: Vec<Value> = r
                    .overlay
                    .blocks
                    .iter()
                    .map(|b| {
                        json!({
                            "text": b.source_text,
                            "left": b.bounding_box.left,
                            "top": b.bounding_box.top,
                            "right": b.bounding_box.right,
                            "bottom": b.bounding_box.bottom,
                        })
                    })
                    .collect();
                ok(json!({
                    "source_code": r.source_code.as_str(),
                    "text": r.overlay.extracted_text,
                    "blocks": blocks,
                }))
            }
            Err(e) => fail(e.message),
        }
    })
}

// ---------------------------------------------------------------- 在图片上翻译（需要 --features ocr）
//
// 流程和上游翻译软件一致：
//   1. zt_ocr_overlay_create     识别图里的文字、翻译，并把原文擦掉（背景补回去）。结果留在这个库里，返回一个编号。
//   2. zt_ocr_overlay_render     把译文按原来的位置、颜色、角度排版画到擦干净的图上，返回新的图片像素。
//   3. zt_ocr_overlay_retranslate 换目标语言时只重新翻译（不用重新识别），然后再 render 一次。
//   4. zt_ocr_overlay_free       用完释放。
// 画字要用字体文件：库自己不带字体，由调用方（C#）告诉它系统里有哪些字体（见 zt_ocr_overlay_render 的 fonts_json）。

#[cfg(feature = "ocr")]
mod overlay_ffi {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{LazyLock, Mutex};

    use translator::PreparedImageOverlay;

    /// 同时最多留几张识别结果（每张都带一份整图像素，留多了占内存）。超过时丢掉最旧的。
    const 最多保留: usize = 4;

    pub static 结果表: LazyLock<Mutex<HashMap<u64, PreparedImageOverlay>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    static 编号: AtomicU64 = AtomicU64::new(1);

    pub fn 存入(overlay: PreparedImageOverlay) -> u64 {
        let id = 编号.fetch_add(1, Ordering::SeqCst);
        let mut 表 = 结果表.lock().unwrap_or_else(|e| e.into_inner());
        while 表.len() >= 最多保留 {
            if let Some(最旧) = 表.keys().min().copied() {
                表.remove(&最旧);
            } else {
                break;
            }
        }
        表.insert(id, overlay);
        id
    }
}

/// 调用方告诉库"系统里有哪些字体"。fonts_json 的格式：
///   {"default":[{"path":"C:\\Windows\\Fonts\\segoeui.ttf","index":0}, ...],
///    "han":[...], "han:ja":[...], "han:zh-hant":[...], "arabic":[...], "devanagari":[...], ...}
/// 键是文字体系名（小写），中日韩汉字可以再加语言后缀（"han:ja"）。找字体时先找最具体的键，再找文字体系，最后找 default，
/// 把找到的全部按这个顺序交给渲染器当"备选链"（某个字这个字体里没有就换下一个）。
#[cfg(feature = "ocr")]
struct 宿主字体 {
    表: std::collections::HashMap<String, Vec<translator::font_provider::FontHandle>>,
}

#[cfg(feature = "ocr")]
impl 宿主字体 {
    fn 解析(json_text: &str) -> Result<Self, String> {
        use translator::font_provider::FontHandle;
        let v: Value = serde_json::from_str(json_text).map_err(|e| format!("字体表不是有效的 JSON：{e}"))?;
        let obj = v.as_object().ok_or("字体表应该是一个 JSON 对象")?;
        let mut 表 = std::collections::HashMap::new();
        for (键, 列表) in obj {
            let mut 句柄们 = Vec::new();
            for 项 in 列表.as_array().into_iter().flatten() {
                let Some(路径) = 项.get("path").and_then(|x| x.as_str()) else { continue };
                let 序号 = 项.get("index").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                if std::path::Path::new(路径).is_file() {
                    句柄们.push(FontHandle::new(路径, 序号));
                }
            }
            表.insert(键.to_lowercase(), 句柄们);
        }
        if 表.values().all(|x| x.is_empty()) {
            return Err("没有找到任何可用的字体文件".to_string());
        }
        Ok(Self { 表 })
    }
}

#[cfg(feature = "ocr")]
impl translator::font_provider::FontProvider for 宿主字体 {
    fn locate(&self, req: &translator::font_provider::FontRequest) -> Vec<translator::font_provider::FontHandle> {
        let 体系 = format!("{:?}", req.script).to_lowercase();
        let mut 键们: Vec<String> = Vec::new();

        // 语言逐级缩短：zh-hant-tw → zh-hant → zh
        let mut 语言 = req.language.to_lowercase();
        while !语言.is_empty() {
            键们.push(format!("{体系}:{语言}"));
            match 语言.rfind('-') {
                Some(i) => 语言.truncate(i),
                None => break,
            }
        }
        键们.push(体系);
        键们.push("default".to_string());

        let mut 结果: Vec<translator::font_provider::FontHandle> = Vec::new();
        for 键 in 键们 {
            if let Some(列表) = self.表.get(&键) {
                for 字体 in 列表 {
                    let mut 字体 = 字体.clone();
                    if req.bold {
                        字体.weight = 700;
                    }
                    if !结果.contains(&字体) {
                        结果.push(字体);
                    }
                }
            }
        }
        结果
    }
}

/// 逐词的位置（图片像素坐标）。引擎给的是带旋转角度的框，这里换成能把它装下的水平矩形（左右上下），
/// 并带上"第几行"，调用方据此做长按选字。
#[cfg(feature = "ocr")]
fn words_json(words: &[translator::ocr::PositionedWord]) -> Value {
    Value::Array(
        words
            .iter()
            .map(|w| {
                let b = &w.bounds;
                let (sin, cos) = (b.angle_radians.sin().abs(), b.angle_radians.cos().abs());
                let hw = (cos * b.width + sin * b.height) * 0.5;
                let hh = (sin * b.width + cos * b.height) * 0.5;
                json!({
                    "text": w.text,
                    "left": b.cx - hw,
                    "top": b.cy - hh,
                    "right": b.cx + hw,
                    "bottom": b.cy + hh,
                    "line": w.line_index,
                })
            })
            .collect(),
    )
}

#[cfg(feature = "ocr")]
fn overlay_json(handle: u64, source_code: &str, o: &translator::PreparedImageOverlay) -> Value {
    let blocks: Vec<Value> = o
        .blocks
        .iter()
        .map(|b| {
            json!({
                "text": b.source_text,
                "translated": b.translated_text,
                "left": b.bounding_box.left,
                "top": b.bounding_box.top,
                "right": b.bounding_box.right,
                "bottom": b.bounding_box.bottom,
            })
        })
        .collect();
    json!({
        "handle": handle,
        "source_code": source_code,
        "text": o.extracted_text,
        "translated_text": o.translated_text,
        "width": o.width,
        "height": o.height,
        "blocks": blocks,
        "source_words": words_json(&o.source_words),
    })
}

/// 识别并翻译一张图（参数同 zt_ocr_recognize），结果留在库里，data 里有 "handle"（编号）。
/// 图里没有文字时返回失败，error 是 "No text found in image..."。
#[cfg(feature = "ocr")]
#[no_mangle]
pub extern "C" fn zt_ocr_overlay_create(
    h: *mut TranslatorSession,
    rgba: *const u8,
    rgba_len: usize,
    width: u32,
    height: u32,
    max_image_size: u32,
    source: *const c_char,
    target: *const c_char,
    min_confidence: u32,
) -> *mut c_char {
    use translator::ocr::OcrSourceSelection;
    use translator::settings::BackgroundMode;

    guard(|| {
        let (Some(s), Some(t)) = (session(h), cstr(target)) else {
            return fail("参数无效");
        };
        if rgba.is_null() || width == 0 || height == 0 {
            return fail("图片为空");
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if expected != Some(rgba_len) {
            return fail(format!(
                "图片像素长度不对：{width}x{height} 应为 {} 字节，实际 {rgba_len}",
                (width as u64) * (height as u64) * 4
            ));
        }
        let pixels = unsafe { std::slice::from_raw_parts(rgba, rgba_len) };

        let selection = match cstr(source).filter(|x| !x.is_empty() && *x != "auto") {
            Some(code) => OcrSourceSelection::specific(code),
            None => OcrSourceSelection::auto(),
        };

        match s.translate_image_rgba(
            pixels,
            width,
            height,
            max_image_size,
            selection,
            t,
            min_confidence,
            None,
            BackgroundMode::AutoDetect,
            None,
        ) {
            Ok(r) => {
                let code = r.source_code.as_str().to_string();
                let id = overlay_ffi::存入(r.overlay);
                let 表 = overlay_ffi::结果表.lock().unwrap_or_else(|e| e.into_inner());
                match 表.get(&id) {
                    Some(o) => ok(overlay_json(id, &code, o)),
                    None => fail("结果丢失"),
                }
            }
            Err(e) => fail(e.message),
        }
    })
}

/// 换目标语言时只重新翻译（不重新识别）。source 是图里文字的语言代码（用 create 返回的 source_code）。
#[cfg(feature = "ocr")]
#[no_mangle]
pub extern "C" fn zt_ocr_overlay_retranslate(
    h: *mut TranslatorSession,
    handle: u64,
    source: *const c_char,
    target: *const c_char,
) -> *mut c_char {
    guard(|| {
        let (Some(s), Some(src), Some(tgt)) = (session(h), cstr(source), cstr(target)) else {
            return fail("参数无效");
        };
        let 旧 = {
            let 表 = overlay_ffi::结果表.lock().unwrap_or_else(|e| e.into_inner());
            match 表.get(&handle) {
                Some(o) => o.clone(),
                None => return fail("这张图的识别结果已经释放了，请重新识别"),
            }
        };
        match s.retranslate_prepared_overlay(旧, src, tgt) {
            Ok(新) => {
                let 回 = overlay_json(handle, src, &新);
                overlay_ffi::结果表
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(handle, 新);
                ok(回)
            }
            Err(e) => fail(e.message),
        }
    })
}

/// 把译文画到图上。成功时 *out_buf / *out_len 是新图的像素（RGBA，宽高和原图一样），用完要调 zt_free_buffer 释放；
/// data 里有 width / height。language 是译文的语言代码（用来在中日韩之间选对字形）。min_font_px 是最小字号（像素）。
#[cfg(feature = "ocr")]
#[no_mangle]
pub extern "C" fn zt_ocr_overlay_render(
    handle: u64,
    fonts_json: *const c_char,
    language: *const c_char,
    min_font_px: f32,
    out_buf: *mut *mut u8,
    out_len: *mut usize,
) -> *mut c_char {
    use translator::image_render::{render_overlay, RenderOptions};

    guard(|| {
        let (Some(字体文本), Some(语言)) = (cstr(fonts_json), cstr(language)) else {
            return fail("参数无效");
        };
        if out_buf.is_null() || out_len.is_null() {
            return fail("参数无效");
        }
        let 字体 = match 宿主字体::解析(字体文本) {
            Ok(f) => f,
            Err(e) => return fail(e),
        };
        let 表 = overlay_ffi::结果表.lock().unwrap_or_else(|e| e.into_inner());
        let Some(prepared) = 表.get(&handle) else {
            return fail("这张图的识别结果已经释放了，请重新识别");
        };
        let opts = RenderOptions {
            language: 语言.to_string(),
            min_font_size_px: min_font_px.max(1.0),
        };
        match render_overlay(prepared, &字体, &opts) {
            Ok(r) => {
                let 词们 = words_json(&r.translated_words);
                let 盒 = r.rgba_bytes.into_boxed_slice();
                let 长 = 盒.len();
                let 指针 = Box::into_raw(盒) as *mut u8;
                unsafe {
                    *out_buf = 指针;
                    *out_len = 长;
                }
                ok(json!({ "width": prepared.width, "height": prepared.height, "words": 词们 }))
            }
            Err(e) => fail(e.to_string()),
        }
    })
}

#[cfg(feature = "ocr")]
#[no_mangle]
pub extern "C" fn zt_ocr_overlay_free(handle: u64) {
    overlay_ffi::结果表
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&handle);
}

/// 释放 zt_ocr_overlay_render 交出去的像素。
#[cfg(feature = "ocr")]
#[no_mangle]
pub extern "C" fn zt_free_buffer(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    unsafe {
        drop(Box::from_raw(std::slice::from_raw_parts_mut(ptr, len)));
    }
}
