//! 数据库结果表的 **JSON 编辑器**（阶段 232）。
//!
//! ## 干什么
//!
//! 用户 2026-12-13：「我希望这个编辑器进行编辑显示的时候能格式化 json, 保存的时候能
//! 去掉多余的空白……方便编辑但又不改变原来的格式」⇒
//!
//! - **显示时**：JSON 美化成多行缩进（好读好改）；
//! - **保存时**：JSON 压成一行（去掉所有多余空白）；
//! - ⛔ **只动空白**：**键序 / 数值字面量 / 字符串转义 / Unicode 一律原样**。
//!
//! ## 为什么自己写，不用 `serde_json`
//!
//! `serde_json` 的 `Value` 默认用 `BTreeMap` ⇒ **键序会被重排**（`{"z":1,"a":2}`
//! 变成 `{"a":2,"z":1}`）；数字会被**重新序列化**（`1e10` → `10000000000.0`、
//! 超长整数掉精度）⇒ 与「不改变原来的格式」直接冲突。开 `preserve_order` +
//! `arbitrary_precision` 能救回来，但要拉 `indexmap`，而且字符串转义仍会被改写
//! （`"\u00e9"` → `"é"`）。
//!
//! ⇒ 这里手写一个**只重排空白**的扫描器：**零依赖、零数据风险**。
//!
//! ## 安全网（重要）
//!
//! **只在「完整解析成功」时才重排** ⇒ 解析器有 bug 的最坏后果只是「不美化」，
//! **绝不可能损坏数据**（退化成原样显示 / 原样保存）。

use crate::i18n::tr;

/// 排版形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// 多行缩进（**显示用**）：一层 2 个空格。
    Pretty,
    /// 一行、字符串外不留任何空白（**保存用**）。
    Compact,
}

/// JSON 哪儿不对（种类 ⇒ 一句中文说明 ⇒ 状态栏提示）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrKind {
    /// 到头了还没写完。
    UnexpectedEnd,
    /// 多出来的字符。
    UnexpectedChar,
    /// 该有键名的地方没有。
    ExpectKey,
    /// 键名后面少了冒号。
    ExpectColon,
    /// 少了逗号或右括号。
    ExpectCommaOrClose,
    /// 该有值的地方没有。
    ExpectValue,
    /// 字符串没闭合。
    UnterminatedString,
    /// 转义写法不合法。
    BadEscape,
    /// 数字写法不合法。
    BadNumber,
    /// JSON 后面还有多余的内容。
    TrailingData,
}

impl ErrKind {
    /// 这个错别的中文说明（进状态栏提示）。
    pub fn message(self) -> &'static str {
        match self {
            Self::UnexpectedEnd => tr("内容到头了，但 JSON 还没写完"),
            Self::UnexpectedChar => tr("这里多了不该有的字符"),
            Self::ExpectKey => tr("这里应该是「键名」"),
            Self::ExpectColon => tr("键名后面少了冒号"),
            Self::ExpectCommaOrClose => tr("这里少了逗号或右括号"),
            Self::ExpectValue => tr("这里应该是一个值"),
            Self::UnterminatedString => tr("字符串没闭合"),
            Self::BadEscape => tr("转义写法不合法"),
            Self::BadNumber => tr("数字写法不合法"),
            Self::TrailingData => tr("JSON 后面还有多余的内容"),
        }
    }
}

/// JSON 解析错误（行列都从 1 起）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsonError {
    /// 第几行。
    pub line: usize,
    /// 第几列（按字符算）。
    pub col: usize,
    /// 错在哪儿。
    pub kind: ErrKind,
}

impl JsonError {
    /// 一句给用户看的话（状态栏用）。
    pub fn message(&self) -> String {
        crate::trf!(
            "JSON 格式有误（第 {line} 行第 {col} 列）：{why} —— 已按原样保存",
            line = self.line,
            col = self.col,
            why = self.kind.message()
        )
    }
}

/// **只重排空白**地把 JSON 重新排版。
///
/// - 键序、数值字面量（`1.0` / `1e10` / 超长整数）、字符串转义（`"\u00e9"`）、
///   Unicode —— **一律原样搬运**；
/// - 解析失败 ⇒ `Err`（**绝不返回半成品**）。
pub fn reformat(text: &str, style: Style) -> Result<String, JsonError> {
    let mut p = Parser::new(text, style);
    p.skip_ws();
    p.parse_value(0)?;
    p.skip_ws();
    if p.peek().is_some() {
        return Err(p.err(ErrKind::TrailingData));
    }
    Ok(p.out)
}

/// 显示用：像 JSON 就美化，**不像 / 解析不了就原样返回**（绝不打断用户阅读）。
pub fn for_display(text: &str) -> String {
    if !looks_like_json(text) {
        return text.to_string();
    }
    match reformat(text, Style::Pretty) {
        Ok(p) => p,
        // ⚠️ **解析不了 ⇒ 原样**（绝不返回半成品，也绝不丢内容）。
        Err(_) => text.to_string(),
    }
}

/// 保存用：像 JSON 就压成一行。
///
/// - **不像 JSON**（首字符不是 `{` / `[`）⇒ 原样返回（`Ok`）；
/// - **像 JSON 但解析不了** ⇒ `Err`（上层：原样保存 ＋ 状态栏提示错在哪）。
pub fn for_save(text: &str) -> Result<String, JsonError> {
    if !looks_like_json(text) {
        return Ok(text.to_string());
    }
    reformat(text, Style::Compact)
}

/// 「像不像 JSON」：去掉前面的空白后**首字符是 `{` 或 `[`**。
///
/// ⚠️ **为什么要卡首字符**：`123` / `"abc"` / `true` 也是合法 JSON ⇒ 若不卡，
///   普通文本列里的这类内容也会被当成 JSON（虽然重排后结果一样，但会让
///   「这是不是 JSON」的判断变得含糊）。
pub fn looks_like_json(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('{') || t.starts_with('[')
}

/// 「是不是一份能用的 JSON」（首字符像 ＋ **能完整解析**）。
pub fn is_json_like(text: &str) -> bool {
    looks_like_json(text) && reformat(text, Style::Compact).is_ok()
}

/* ---------------- 扫描器 ---------------- */

/// 逐 token 扫一遍 JSON，**边扫边排版**（不建 AST ⇒ 键序天然保留）。
struct Parser {
    /// 源码（拆成字符 ⇒ 列号按字符算，多字节字符不会算错）。
    src: Vec<char>,
    /// 当前读到哪儿了。
    pos: usize,
    /// 当前行（1 起）。
    line: usize,
    /// 当前列（1 起）。
    col: usize,
    /// 排版结果。
    out: String,
    /// 要排成什么样。
    style: Style,
}

impl Parser {
    fn new(text: &str, style: Style) -> Self {
        Self {
            src: text.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
            out: String::with_capacity(text.len() + 16),
            style,
        }
    }

    fn peek(&self) -> Option<char> {
        self.src.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.src.get(self.pos).copied()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    /// 跳过空白（源码里的空白**一律不要** ⇒ 重排后的空白由我们自己写）。
    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c == ' ' || c == '\t' || c == '\n' || c == '\r' {
                self.bump();
            } else {
                break;
            }
        }
    }

    /// 在**当前这个字符**的位置上报错。
    fn err(&self, kind: ErrKind) -> JsonError {
        JsonError {
            line: self.line,
            col: self.col,
            kind,
        }
    }

    /// 换行 ＋ 缩进（Compact 模式**什么都不写**）。
    fn indent(&mut self, level: usize) {
        if self.style == Style::Pretty {
            self.out.push('\n');
            for _ in 0..level {
                self.out.push_str("  ");
            }
        }
    }

    /// 解析一个值。
    fn parse_value(&mut self, level: usize) -> Result<(), JsonError> {
        self.skip_ws();
        match self.peek() {
            Some('{') => self.parse_object(level),
            Some('[') => self.parse_array(level),
            Some('"') => {
                let s = self.scan_string()?;
                self.out.push_str(&s);
                Ok(())
            }
            Some('t') => {
                let s = self.scan_literal("true")?;
                self.out.push_str(&s);
                Ok(())
            }
            Some('f') => {
                let s = self.scan_literal("false")?;
                self.out.push_str(&s);
                Ok(())
            }
            Some('n') => {
                let s = self.scan_literal("null")?;
                self.out.push_str(&s);
                Ok(())
            }
            Some(c) if c == '-' || c.is_ascii_digit() => {
                let s = self.scan_number()?;
                self.out.push_str(&s);
                Ok(())
            }
            None => Err(self.err(ErrKind::UnexpectedEnd)),
            Some(_) => Err(self.err(ErrKind::ExpectValue)),
        }
    }

    /// 解析一个对象 `{ … }`。
    fn parse_object(&mut self, level: usize) -> Result<(), JsonError> {
        self.bump(); // '{'
        self.out.push('{');
        self.skip_ws();
        if self.peek() == Some('}') {
            // ⚠️ **空对象留在一行**（`{}`）—— 拆成三行反而更怪。
            self.bump();
            self.out.push('}');
            return Ok(());
        }
        loop {
            self.indent(level + 1);
            self.skip_ws();
            if self.peek() != Some('"') {
                return Err(self.err(if self.peek().is_none() {
                    ErrKind::UnexpectedEnd
                } else {
                    ErrKind::ExpectKey
                }));
            }
            let key = self.scan_string()?;
            self.out.push_str(&key);
            self.skip_ws();
            match self.peek() {
                Some(':') => {
                    self.bump();
                    self.out.push(':');
                    if self.style == Style::Pretty {
                        self.out.push(' ');
                    }
                }
                None => return Err(self.err(ErrKind::UnexpectedEnd)),
                Some(_) => return Err(self.err(ErrKind::ExpectColon)),
            }
            self.parse_value(level + 1)?;
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump();
                    self.out.push(',',);
                }
                Some('}') => {
                    self.bump();
                    self.indent(level);
                    self.out.push('}');
                    return Ok(());
                }
                None => return Err(self.err(ErrKind::UnexpectedEnd)),
                Some(_) => return Err(self.err(ErrKind::ExpectCommaOrClose)),
            }
        }
    }

    /// 解析一个数组 `[ … ]`。
    fn parse_array(&mut self, level: usize) -> Result<(), JsonError> {
        self.bump(); // '['
        self.out.push('[');
        self.skip_ws();
        if self.peek() == Some(']') {
            self.bump();
            self.out.push(']');
            return Ok(());
        }
        loop {
            self.indent(level + 1);
            self.parse_value(level + 1)?;
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump();
                    self.out.push(',',);
                }
                Some(']') => {
                    self.bump();
                    self.indent(level);
                    self.out.push(']');
                    return Ok(());
                }
                None => return Err(self.err(ErrKind::UnexpectedEnd)),
                Some(_) => return Err(self.err(ErrKind::ExpectCommaOrClose)),
            }
        }
    }

    /// 扫一个字符串，**原文返回**（含引号与转义序列 ⇒ 一个字都不改）。
    fn scan_string(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        self.bump(); // 开引号
        loop {
            match self.peek() {
                None => return Err(self.err(ErrKind::UnterminatedString)),
                Some('"') => {
                    self.bump();
                    break;
                }
                Some('\\') => {
                    self.bump();
                    match self.peek() {
                        Some('"') | Some('\\') | Some('/') | Some('b') | Some('f')
                        | Some('n') | Some('r') | Some('t') => {
                            self.bump();
                        }
                        Some('u') => {
                            self.bump();
                            for _ in 0..4 {
                                match self.peek() {
                                    Some(c) if c.is_ascii_hexdigit() => {
                                        self.bump();
                                    }
                                    _ => return Err(self.err(ErrKind::BadEscape)),
                                }
                            }
                        }
                        Some(_) => return Err(self.err(ErrKind::BadEscape)),
                        None => return Err(self.err(ErrKind::UnterminatedString)),
                    }
                }
                // ⚠️ **控制字符在字符串里不合法**（RFC 8259）⇒ 报错。
                Some(c) if (c as u32) < 0x20 => {
                    return Err(self.err(ErrKind::UnexpectedChar));
                }
                Some(_) => {
                    self.bump();
                }
            }
        }
        Ok(self.src[start..self.pos].iter().collect())
    }

    /// 扫一个数字，**原文返回**（`1.0` / `1e10` / 超长整数都不被改写）。
    fn scan_number(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.bump();
        }
        match self.peek() {
            Some('0') => {
                self.bump();
            }
            Some(c) if c.is_ascii_digit() => {
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.bump();
                }
            }
            _ => return Err(self.err(ErrKind::BadNumber)),
        }
        if self.peek() == Some('.') {
            self.bump();
            if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                return Err(self.err(ErrKind::BadNumber));
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.bump();
            }
        }
        if matches!(self.peek(), Some('e') | Some('E')) {
            self.bump();
            if matches!(self.peek(), Some('+') | Some('-')) {
                self.bump();
            }
            if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                return Err(self.err(ErrKind::BadNumber));
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.bump();
            }
        }
        Ok(self.src[start..self.pos].iter().collect())
    }

    /// 扫一个字面量（`true` / `false` / `null`）。
    fn scan_literal(&mut self, word: &str) -> Result<String, JsonError> {
        let start = self.pos;
        for c in word.chars() {
            match self.peek() {
                Some(x) if x == c => {
                    self.bump();
                }
                _ => return Err(self.err(ErrKind::UnexpectedChar)),
            }
        }
        Ok(self.src[start..self.pos].iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **美化 → 压回去 ⇒ 与原串逐字节相同**（只动空白 ⇒ 往返无损）。
    #[test]
    fn 往返无损() {
        let src = r#"{"a":1,"b":[1,2],"c":{"d":"e"}}"#;
        let pretty = reformat(src, Style::Pretty).expect("应当能解析");
        assert_eq!(
            pretty,
            "{\n  \"a\": 1,\n  \"b\": [\n    1,\n    2\n  ],\n  \"c\": {\n    \"d\": \"e\"\n  }\n}"
        );
        let back = reformat(&pretty, Style::Compact).expect("应当能解析");
        assert_eq!(back, src, "美化再压回去，应当与原串逐字节相同");
    }

    /// **键序保留**（`serde_json` 会把它按字母排 ⇒ 这正是我们不用的原因）。
    #[test]
    fn 键序保留() {
        let src = r#"{"z":1,"a":2,"m":3}"#;
        assert_eq!(
            reformat(src, Style::Compact).expect("应当能解析"),
            src,
            "键序被重排了"
        );
    }

    /// **数值字面量保留**（不被重新序列化）。
    #[test]
    fn 数值字面量保留() {
        let src = r#"{"a":1.0,"b":1e10,"c":-0.5,"d":123456789012345678901234567890}"#;
        assert_eq!(
            reformat(src, Style::Compact).expect("应当能解析"),
            src,
            "数值字面量被改写了"
        );
    }

    /// **字符串转义保留**（`"\u00e9"` 不能变成 `"é"`）。
    #[test]
    fn 字符串转义保留() {
        let src = r#"{"a":"x\"y","b":"\u00e9","c":"p\\q"}"#;
        assert_eq!(
            reformat(src, Style::Compact).expect("应当能解析"),
            src,
            "字符串转义被改写了"
        );
    }

    /// **不是 JSON 的文本一个字都不动**。
    #[test]
    fn 不是json就不动() {
        for s in ["hello world", "", "123", "\"str\"", "true", "  hello  "] {
            assert_eq!(for_display(s), s, "普通文本被改了：{s:?}");
            assert_eq!(for_save(s).expect("不该报错"), s, "普通文本被改了：{s:?}");
        }
    }

    /// **坏 JSON：显示原样、保存报错并指出位置**。
    #[test]
    fn 坏json原样且报错带位置() {
        let bad = r#"{"a":}"#;
        assert_eq!(for_display(bad), bad, "坏 JSON 不该被美化");
        let e = for_save(bad).expect_err("坏 JSON 应当报错");
        assert_eq!(e.line, 1);
        assert_eq!(e.col, 6, "报错位置应当指向那个右花括号");
        assert_eq!(e.kind, ErrKind::ExpectValue);
    }

    /// **空容器留在一行**。
    #[test]
    fn 空容器留在一行() {
        assert_eq!(reformat("{}", Style::Pretty).expect("应当能解析"), "{}");
        assert_eq!(reformat("[]", Style::Pretty).expect("应当能解析"), "[]");
        assert_eq!(
            reformat(r#"{"a":{},"b":[]}"#, Style::Pretty).expect("应当能解析"),
            "{\n  \"a\": {},\n  \"b\": []\n}"
        );
    }

    /// **中文不乱码、嵌套结构正确**。
    #[test]
    fn 中文与嵌套() {
        let src = r#"{"名":"值","n":[{"x":1}]}"#;
        let pretty = reformat(src, Style::Pretty).expect("应当能解析");
        assert!(pretty.contains("\"名\": \"值\""), "中文坏了：{pretty}");
        assert_eq!(reformat(&pretty, Style::Compact).expect("应当能解析"), src);
    }

    /// **尾随逗号不合法**（`{"a":1,}` ⇒ 报错）。
    #[test]
    fn 尾随逗号不合法() {
        assert!(reformat(r#"{"a":1,}"#, Style::Compact).is_err());
        assert!(reformat("[1,2,]", Style::Compact).is_err());
    }

    /// **后面还有东西 ⇒ 报错**（不是悄悄丢掉）。
    #[test]
    fn 后面有多余内容不合法() {
        assert_eq!(
            reformat(r#"{"a":1} x"#, Style::Compact)
                .expect_err("应当报错")
                .kind,
            ErrKind::TrailingData
        );
    }

    /// **字符串里的空白与换行不动**（重排只管结构上的空白）。
    #[test]
    fn 字符串里的空白不动() {
        let src = r#"{"a":"  有  空格  ","b":"换\n行"}"#;
        assert_eq!(
            reformat(src, Style::Compact).expect("应当能解析"),
            src,
            "字符串内容被改了"
        );
    }
}
