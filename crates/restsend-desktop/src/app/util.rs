use super::*;

pub(super) fn first_letter(name: &str) -> String {
    name.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

pub(super) fn preview_for_message(message: &Message, lang: Lang) -> Option<String> {
    match &message.kind {
        MessageKind::Text { text } => Some(text.get(lang).to_string()),
        MessageKind::Markdown { text } => Some(
            text.get(lang)
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("")
                .trim_start_matches('#')
                .trim()
                .to_string(),
        ),
        MessageKind::BotCard(card) => Some(card.title.get(lang).to_string()),
        MessageKind::Image(card) if !card.caption.zh.is_empty() => {
            Some(card.caption.get(lang).to_string())
        }
        MessageKind::Image(_) => Some(t(lang, "image_placeholder").to_string()),
        MessageKind::Voice(_) => Some(t(lang, "voice_message").to_string()),
        MessageKind::File(card) => Some(card.name.get(lang).to_string()),
        MessageKind::Recalled => match lang {
            Lang::Zh => Some(format!(
                "{} 撤回了一条消息",
                if message.from == Sender::Me {
                    "你"
                } else {
                    message.sender_name(lang)
                }
            )),
            Lang::En => Some(format!(
                "{} recalled a message",
                if message.from == Sender::Me {
                    "You"
                } else {
                    message.sender_name(lang)
                }
            )),
        },
        _ => None,
    }
}

pub(super) fn same_logical_message(a: &Message, b: &Message) -> bool {
    a.id == b.id
}

pub(super) fn write_clipboard_image(image: &ClipboardImage) -> Option<PathBuf> {
    let dir = platform::data_dir().join("clipboard");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("paste-{}.png", now_millis()));
    std::fs::write(&path, image.png()).ok()?;
    Some(path)
}

const MAX_IMAGE_FILE_BYTES: usize = 32 * 1024 * 1024;
const MAX_IMAGE_SIDE: u32 = 16_384;
const MAX_IMAGE_PIXELS: u64 = 64_000_000;

fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || !bytes.starts_with(PNG_SIGNATURE) || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((width, height))
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return None;
    }
    let mut i = 2usize;
    while i + 3 < bytes.len() {
        if bytes[i] != 0xff {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xff {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xd8 || marker == 0xd9 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let segment_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if segment_len < 2 || i + segment_len > bytes.len() {
            break;
        }
        if matches!(
            marker,
            0xc0 | 0xc1
                | 0xc2
                | 0xc3
                | 0xc5
                | 0xc6
                | 0xc7
                | 0xc9
                | 0xca
                | 0xcb
                | 0xcd
                | 0xce
                | 0xcf
        ) && segment_len >= 7
        {
            let height = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return Some((width, height));
        }
        i += segment_len;
    }
    None
}

fn checked_image_dimensions(width: u32, height: u32) -> Result<(u32, u32), String> {
    if width == 0
        || height == 0
        || width > MAX_IMAGE_SIDE
        || height > MAX_IMAGE_SIDE
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err("image dimensions exceed safety limit".into());
    }
    Ok((width, height))
}

pub(super) fn decode_bitmap(bytes: &[u8]) -> Result<Bitmap, String> {
    if bytes.len() > MAX_IMAGE_FILE_BYTES {
        return Err("image file is too large".into());
    }
    if bytes.starts_with(b"\x89PNG") {
        let (width, height) =
            png_dimensions(bytes).ok_or_else(|| "invalid PNG header".to_string())?;
        checked_image_dimensions(width, height)?;
        Bitmap::from_png(bytes).map_err(|e| e.to_string())
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        let (width, height) =
            jpeg_dimensions(bytes).ok_or_else(|| "invalid JPEG header".to_string())?;
        checked_image_dimensions(width, height)?;
        Bitmap::from_jpeg(bytes).map_err(|e| e.to_string())
    } else {
        Err("unsupported image format".into())
    }
}

pub(super) fn read_image_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if metadata.len() > MAX_IMAGE_FILE_BYTES as u64 {
        return Err("image file is too large".into());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

pub(super) fn load_bitmap_path(path: &str) -> Option<Bitmap> {
    if path.trim().is_empty() {
        return None;
    }
    let bytes = read_image_file(std::path::Path::new(path)).ok()?;
    decode_bitmap(&bytes).ok()
}

pub(super) fn cover_bitmap(source: &Bitmap, target_w: u32, target_h: u32) -> Bitmap {
    let (sw, sh) = source.size();
    let sw = sw.max(1);
    let sh = sh.max(1);
    let tw = target_w.max(1);
    let th = target_h.max(1);
    let source_aspect = sw as f32 / sh as f32;
    let target_aspect = tw as f32 / th as f32;
    let (crop_w, crop_h) = if source_aspect > target_aspect {
        (sh as f32 * target_aspect, sh as f32)
    } else {
        (sw as f32, sw as f32 / target_aspect)
    };
    let x0 = (sw as f32 - crop_w) / 2.0;
    let y0 = (sh as f32 - crop_h) / 2.0;
    let rgba = source.rgba();
    let mut out = vec![0u8; tw as usize * th as usize * 4];
    let pixel = |x: usize, y: usize| -> [f32; 4] {
        let at = (y * sw as usize + x) * 4;
        [
            rgba[at] as f32,
            rgba[at + 1] as f32,
            rgba[at + 2] as f32,
            rgba[at + 3] as f32,
        ]
    };
    for ty in 0..th {
        let sy = (y0 + (ty as f32 + 0.5) / th as f32 * crop_h - 0.5).clamp(0.0, (sh - 1) as f32);
        let sy0 = sy.floor() as usize;
        let sy1 = (sy0 + 1).min(sh as usize - 1);
        let fy = sy - sy0 as f32;
        for tx in 0..tw {
            let sx =
                (x0 + (tx as f32 + 0.5) / tw as f32 * crop_w - 0.5).clamp(0.0, (sw - 1) as f32);
            let sx0 = sx.floor() as usize;
            let sx1 = (sx0 + 1).min(sw as usize - 1);
            let fx = sx - sx0 as f32;
            let p00 = pixel(sx0, sy0);
            let p10 = pixel(sx1, sy0);
            let p01 = pixel(sx0, sy1);
            let p11 = pixel(sx1, sy1);
            let at = ((ty * tw + tx) * 4) as usize;
            for c in 0..4 {
                let top = p00[c] * (1.0 - fx) + p10[c] * fx;
                let bottom = p01[c] * (1.0 - fx) + p11[c] * fx;
                out[at + c] = (top * (1.0 - fy) + bottom * fy).round() as u8;
            }
        }
    }
    Bitmap::from_rgba(tw, th, out).unwrap_or_else(|| source.clone())
}

pub(super) fn url_host(raw: &str) -> String {
    reqwest::Url::parse(raw.trim())
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_default()
}

pub(super) fn auth_endpoint_host(state: &AppState, account_id: &str) -> String {
    let raw = state
        .accounts
        .iter()
        .find(|a| a.id == account_id)
        .and_then(|a| a.real.as_ref())
        .map(|r| r.endpoint.as_str())
        .unwrap_or_default();
    reqwest::Url::parse(raw)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_default()
}

fn validated_external_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 4096
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    parsed.host_str()?;
    Some(parsed.to_string())
}

pub(super) fn open_url_external(ui: &mut Ui<'_>, raw: &str) {
    let Some(url) = validated_external_url(raw) else {
        return;
    };
    // Never route untrusted URLs through cmd.exe: `&`, quotes and `%VAR%`
    // would be interpreted by the command shell. explorer.exe opens URLs via
    // the shell directly with a quoted argument vector.
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("explorer.exe").arg(&url).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(&url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(&url).spawn()
    };
    if result.is_err() {
        ui.toast(&url);
    }
}

pub(super) fn open_path_external(ui: &mut Ui<'_>, path: &std::path::Path) {
    if !path.exists() {
        return;
    }
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("explorer.exe").arg(path).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path).spawn()
    };
    if result.is_err() {
        ui.toast(path.to_string_lossy().to_string());
    }
}

pub(super) fn shortcut_pressed(ui: &Ui<'_>, shortcut: &str) -> bool {
    Shortcut::parse(shortcut)
        .map(|sc| ui.shortcut_pressed(sc))
        .unwrap_or(false)
}

pub fn app_icon() -> Bitmap {
    if let Some(bytes) = bootstrap::load().oem_icon_bytes() {
        if let Ok(bitmap) = Bitmap::from_png(&bytes) {
            return bitmap;
        }
    }
    Bitmap::from_png(include_bytes!("../../../../desktop/assets/icon.png"))
        .expect("bundled desktop icon is a valid PNG")
}

pub fn main_window_options() -> Options {
    Options::new(bootstrap::load().brand_title())
        .size(1400, 900)
        .min_size(1100, 680)
        .icon(app_icon())
}

pub(super) fn app_icon_with_badge(has_unread: bool) -> Bitmap {
    let base = app_icon();
    if !has_unread {
        return base;
    }
    let (w, h) = base.size();
    let mut rgba = base.rgba().to_vec();
    let cx = w as f32 * 0.78;
    let cy = h as f32 * 0.22;
    let r = w as f32 * 0.155;
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r + 2.5 {
                continue;
            }
            let at = ((y * w + x) * 4) as usize;
            let (pr, pg, pb, pa) = (rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]);
            let ring = (r + 2.5 - dist).clamp(0.0, 1.0);
            let dot = (r - dist).clamp(0.0, 1.0);
            let mut out = [pr as f32, pg as f32, pb as f32, pa as f32];
            // White ring then red dot.
            let white = [255.0, 255.0, 255.0];
            for (i, channel) in white.iter().enumerate() {
                out[i] = out[i] * (1.0 - ring) + channel * ring;
            }
            let red = [228.0, 72.0, 77.0];
            for (i, channel) in red.iter().enumerate() {
                out[i] = out[i] * (1.0 - dot) + channel * dot;
            }
            out[3] = out[3].max(ring * 255.0);
            rgba[at] = out[0].round().clamp(0.0, 255.0) as u8;
            rgba[at + 1] = out[1].round().clamp(0.0, 255.0) as u8;
            rgba[at + 2] = out[2].round().clamp(0.0, 255.0) as u8;
            rgba[at + 3] = out[3].round().clamp(0.0, 255.0) as u8;
        }
    }
    Bitmap::from_rgba(w, h, rgba).unwrap_or(base)
}

pub(super) fn tray_menu(lang: Lang, unread: u32) -> TrayMenu {
    let mut menu = TrayMenu::new();
    if unread > 0 {
        let label = match lang {
            Lang::Zh => format!("{unread} 条未读消息"),
            Lang::En => format!("{unread} unread"),
        };
        menu = menu.item(TrayItem::new("unread", label).disabled(true));
    }
    let brand = bootstrap::load().brand_title();
    menu.item(TrayItem::new("open", format!("{brand}")))
        .item(TrayItem::new(
            "sync",
            match lang {
                Lang::Zh => "立即同步",
                Lang::En => "Sync now",
            },
        ))
        .separator()
        .item(TrayItem::new(
            "quit",
            match lang {
                Lang::Zh => "退出",
                Lang::En => "Quit",
            },
        ))
}

pub(super) fn pick<'a>(lang: Lang, zh: &'a str, en: &'a str) -> &'a str {
    match lang {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_decompression_bomb_headers_and_oversized_files() {
        let mut png = vec![0u8; 33];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[8..12].copy_from_slice(&13u32.to_be_bytes());
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&50_000u32.to_be_bytes());
        png[20..24].copy_from_slice(&50_000u32.to_be_bytes());
        assert!(decode_bitmap(&png).is_err());
        assert!(decode_bitmap(&vec![0u8; MAX_IMAGE_FILE_BYTES + 1]).is_err());
    }

    #[test]
    fn external_url_validation_rejects_shell_and_script_schemes() {
        assert!(validated_external_url("https://example.com/a?x=1&y=2").is_some());
        assert!(validated_external_url("javascript:alert(1)").is_none());
        assert!(validated_external_url("file:///etc/passwd").is_none());
        assert!(validated_external_url("https://example.com/\ncalc").is_none());
        assert!(validated_external_url("").is_none());
    }

    #[test]
    fn accepts_bounded_png_dimensions() {
        let mut png = vec![0u8; 33];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&64u32.to_be_bytes());
        png[20..24].copy_from_slice(&64u32.to_be_bytes());
        assert_eq!(png_dimensions(&png), Some((64, 64)));
        assert_eq!(checked_image_dimensions(64, 64), Ok((64, 64)));
    }
}
