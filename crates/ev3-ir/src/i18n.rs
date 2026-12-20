//! Message table: Traditional Chinese first, English second. Every user-visible string of the
//! core crates goes through here (`key -> (zh-Hant, en)`).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    ZhHant,
    En,
}

impl Lang {
    pub fn parse(s: &str) -> Option<Lang> {
        match s.to_ascii_lowercase().as_str() {
            "zh" | "zh-hant" | "zh-tw" | "zh_tw" | "tw" => Some(Lang::ZhHant),
            "en" | "en-us" | "english" => Some(Lang::En),
            _ => None,
        }
    }
}

/// (key, zh-Hant, en)
pub static MESSAGES: &[(&str, &str, &str)] = &[
    // type names (used as arguments)
    ("type.number", "數字", "number"),
    ("type.bool", "真假值", "true/false"),
    ("type.text", "文字", "text"),
    ("type.array", "數字陣列", "number array"),
    ("type.nothing", "（沒有值）", "(no value)"),
    // lexer
    ("lex.bad_char", "看不懂的字元「{ch}」", "Unexpected character '{ch}'"),
    ("lex.unterminated_string", "文字少了結尾的引號", "Text is missing its closing quote"),
    ("lex.tab", "請用空白鍵縮排，不要用 Tab 鍵", "Use spaces for indentation, not tabs"),
    ("lex.bad_indent", "縮排沒有對齊：這一行要跟上面某一層的開頭對齊", "Indentation does not line up with any outer block"),
    ("lex.bad_number", "數字格式不正確：{text}", "Invalid number: {text}"),
    // parser
    ("parse.expected", "這裡應該是 {expected}，但看到 {found}", "Expected {expected} but found {found}"),
    ("parse.expected_block", "冒號「:」後面要換行，並把裡面的指令縮排", "Expected an indented block after ':'"),
    ("parse.unexpected_indent", "這一行不應該縮排", "Unexpected indentation"),
    ("parse.unknown_statement", "看不懂這個指令：{found}", "Unknown statement: {found}"),
    ("parse.not_a_statement", "這是一個值，不是指令（是不是忘了寫「變數 = 」？）", "This is a value, not a statement (missing 'name = '?)"),
    ("parse.unknown_member", "{object} 沒有「{member}」", "{object} has no '{member}'"),
    ("parse.unknown_name", "不認識「{name}」", "Unknown name '{name}'"),
    ("parse.bad_port", "埠「{port}」不正確（感測器用 1-4，馬達用 A-D）", "Invalid port '{port}' (sensors use 1-4, motors use A-D)"),
    ("parse.bad_pair", "兩顆馬達要寫成像 BC 這樣兩個不同的字母", "Two motors are written like BC (two different letters)"),
    ("parse.arg_count", "{name} 需要 {expected} 個參數，但給了 {found} 個", "{name} takes {expected} argument(s) but {found} were given"),
    ("parse.unknown_named_arg", "{name} 沒有叫做「{arg}」的參數", "{name} has no parameter named '{arg}'"),
    ("parse.const_required", "{what} 必須直接寫固定的值", "{what} must be a constant"),
    ("parse.var_literal", "變數的初始值要是固定值：數字、\"文字\"、True/False 或 [1, 2, 3]", "A variable's initial value must be a constant: number, \"text\", True/False or [1, 2, 3]"),
    ("parse.top_level_only", "{what} 只能寫在最外層（不能縮排）", "{what} is only allowed at the top level (not indented)"),
    ("parse.bad_type", "不認識的型別「{name}」（可用 number、bool、text）", "Unknown type '{name}' (use number, bool or text)"),
    ("parse.assign_target", "只能把值放進變數或陣列的格子", "Only a variable or an array element can be assigned"),
    ("parse.bad_light", "燈號顏色只有 green、orange、red", "Light colours are green, orange and red"),
    // checker
    ("check.undefined_var", "沒有叫做「{name}」的變數（先用 var {name} = 0 宣告）", "Unknown variable '{name}' (declare it first: var {name} = 0)"),
    ("check.duplicate_var", "變數「{name}」重複宣告了", "Variable '{name}' is declared twice"),
    ("parse.image_literal", "image 的內容要寫成 \"寬x高:資料\"，例如 image logo = \"4x3:1,2,2,2,1,1,2,1\"", "An image is written image name = \"WxH:data\", for example image logo = \"4x3:1,2,2,2,1,1,2,1\""),
    ("parse.image_name", "screen.image 的第一個參數是圖片的名字，例如 screen.image(logo, 10, 20)", "The first argument of screen.image is the name of an image, e.g. screen.image(logo, 10, 20)"),
    ("check.duplicate_image", "圖片「{name}」重複了", "Image '{name}' is declared twice"),
    ("check.bad_image", "圖片「{name}」的資料不對（大小要在 178 × 128 以內，資料要剛好填滿）", "Image '{name}' is not valid (at most 178 x 128, and the data must fill it exactly)"),
    ("check.undefined_image", "沒有叫做「{name}」的圖片（先在畫板畫一張，或寫 image {name} = ...）", "Unknown image '{name}' (draw one in the drawing pad, or write image {name} = ...)"),
    ("check.duplicate_function", "積木「{name}」重複定義了", "Block '{name}' is defined twice"),
    ("check.duplicate_param", "參數「{name}」重複了", "Parameter '{name}' appears twice"),
    ("check.undefined_function", "沒有叫做「{name}」的自訂積木（def）", "Unknown block '{name}' (def)"),
    ("check.type_mismatch", "{what} 需要{expected}，但這裡是{found}", "{what} needs a {expected} value but got a {found} value"),
    ("check.break_outside_loop", "break 只能用在迴圈裡面", "break can only be used inside a loop"),
    ("check.recursion", "自訂積木「{name}」會呼叫到自己；EV3 不支援遞迴", "Block '{name}' calls itself; the EV3 does not support recursion"),
    ("check.not_array", "「{name}」不是陣列", "'{name}' is not an array"),
    ("check.reserved", "「{name}」是保留字，不能當名稱", "'{name}' is a reserved word and cannot be used as a name"),
    ("check.range", "{what} 必須在 {min} 到 {max} 之間", "{what} must be between {min} and {max}"),
    ("check.same_ports", "兩顆馬達不能是同一個埠", "The two motors must use different ports"),
    ("check.text_op", "文字只能用 + 連接，或用 == / != 比較", "Text can only be joined with + or compared with == / !="),
    ("check.motor_kind_conflict", "埠 {port} 同時被當成大型馬達和中型馬達使用", "Port {port} is used both as a large and as a medium motor"),
    ("check.text_too_long", "文字太長（最多 {max} 個位元組；中文字一個佔 3 個位元組）", "Text is too long (max {max} bytes)"),
    ("check.no_glyph", "「{chars}」沒有字型，螢幕上會畫成方框", "No glyph for '{chars}': the screen shows a box instead"),
    ("check.unsupported", "這個 EV3-G 積木（{target}）無法在 EV3 Studio 執行，只會在匯出時保留", "This EV3-G block ({target}) cannot run in EV3 Studio; it is only kept for export"),
    // what-names
    ("what.condition", "條件", "The condition"),
    ("what.value", "這個值", "This value"),
    ("what.port", "埠號", "The port"),
    ("what.timer", "計時器編號", "The timer number"),
    ("what.font", "字型大小", "The font size"),
    ("what.argument", "參數", "The argument"),
    ("what.index", "陣列位置", "The array index"),
    ("what.operand", "運算的值", "The operand"),
    ("what.count", "重複次數", "The repeat count"),
    // compiler
    ("compile.too_many_locals", "程式太大：暫存空間不夠", "Program too large: out of local variable space"),
    ("compile.internal", "編譯器內部錯誤：{msg}", "Internal compiler error: {msg}"),
];

pub fn tr(lang: Lang, key: &str) -> Option<&'static str> {
    MESSAGES.iter().find(|m| m.0 == key).map(|m| match lang {
        Lang::ZhHant => m.1,
        Lang::En => m.2,
    })
}

/// Code point ranges of emoji, pictographs and symbol glyphs (arrows, geometric shapes such as
/// the play triangle U+25B6 and stop square U+25A0, the gear U+2699, check marks, ...). UI
/// strings are plain text: icons are drawn by the GUI components (Lucide), never put into message
/// tables. Keep in sync with `app/tests/no-emoji.test.ts`.
pub const EMOJI_RANGES: &[(u32, u32)] = &[
    (0x2190, 0x21FF),   // arrows (incl. undo/redo arrows U+21B6, U+21B7)
    (0x2300, 0x23FF),   // miscellaneous technical (media control symbols)
    (0x2460, 0x24FF),   // enclosed alphanumerics
    (0x25A0, 0x25FF),   // geometric shapes (squares, triangles, circles)
    (0x2600, 0x26FF),   // miscellaneous symbols (gear, warning sign, stars, no entry)
    (0x2700, 0x27BF),   // dingbats (check marks, multiplication x, raised hand)
    (0x27F0, 0x27FF),   // supplemental arrows A
    (0x2900, 0x297F),   // supplemental arrows B
    (0x2B00, 0x2BFF),   // miscellaneous symbols and arrows (bold arrows, star)
    (0x1F000, 0x1FAFF), // emoji and pictographs
    (0xFE0F, 0xFE0F),   // emoji presentation selector
    (0x200D, 0x200D),   // zero width joiner (emoji sequences)
    (0x203C, 0x203C),   // double exclamation mark
    (0x2049, 0x2049),   // exclamation question mark
    (0x2139, 0x2139),   // information source
    (0x3297, 0x3297),   // circled ideograph congratulation
    (0x3299, 0x3299),   // circled ideograph secret
];

/// First emoji / pictograph / symbol glyph in `s` (see [`EMOJI_RANGES`]), if any.
pub fn find_emoji(s: &str) -> Option<char> {
    s.chars().find(|c| {
        let c = *c as u32;
        EMOJI_RANGES.iter().any(|&(lo, hi)| (lo..=hi).contains(&c))
    })
}
