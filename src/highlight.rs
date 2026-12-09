//! Small, fast syntax highlighter for diff lines.
//!
//! Not a parser: a per-language tokenizer (keywords, strings, comments, numbers,
//! annotations, calls, XML tags) that keeps a little state across lines (block
//! comments, multi-line strings, open XML tags). It handles the languages that make
//! up most of AOSP and common projects and costs microseconds per line.

use std::ops::Range;

use gpui::{rgb, HighlightStyle, Hsla};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Keyword,
    String,
    Number,
    Comment,
    Annotation,
    Function,
    Constant,
    Type,
    Tag,
    Attr,
    Key,
}

impl Tok {
    pub fn color(self) -> Hsla {
        // JetBrains "New UI" dark palette.
        let c = match self {
            Tok::Keyword => 0xcf8e6d,
            Tok::String => 0x6aab73,
            Tok::Number => 0x2aacb8,
            Tok::Comment => 0x7a7e85,
            Tok::Annotation => 0xb3ae60,
            Tok::Function => 0x56a8f5,
            Tok::Constant => 0xc77dbb,
            Tok::Type => 0x16baac,
            Tok::Tag => 0xd5b778,
            Tok::Attr => 0xbababa,
            Tok::Key => 0xc77dbb,
        };
        rgb(c).into()
    }

    pub fn style(self) -> HighlightStyle {
        HighlightStyle {
            color: Some(self.color()),
            font_style: (self == Tok::Comment).then_some(gpui::FontStyle::Italic),
            ..Default::default()
        }
    }
}

pub type Spans = Vec<(Range<usize>, Tok)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    CLike,
    Hash,
    Xml,
    Json,
    Markdown,
    Sql,
    Plain,
}

#[derive(Clone, Copy)]
pub struct Lang {
    family: Family,
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    /// `"""` strings (Kotlin, Python, Java text blocks, Groovy).
    triple: bool,
    /// `'` delimits strings (not only chars).
    single_quote_strings: bool,
    /// `#` at line start is a preprocessor directive (C/C++).
    preprocessor: bool,
    /// `@Ident` is an annotation / decorator.
    annotations: bool,
    /// `//` and `/* */` comments in a hash-comment language (e.g. none) or vice versa.
    slash_comments: bool,
    hash_comments: bool,
    dash_comments: bool,
}

const JAVA_KW: &[&str] = &[
    "abstract",
    "assert",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "interface",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "volatile",
    "while",
    "var",
    "record",
    "sealed",
    "permits",
    "yield",
    "true",
    "false",
    "null",
    "boolean",
    "byte",
    "char",
    "short",
    "int",
    "long",
    "float",
    "double",
    "void",
];
const KOTLIN_KW: &[&str] = &[
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
    "by",
    "catch",
    "constructor",
    "delegate",
    "dynamic",
    "field",
    "file",
    "finally",
    "get",
    "import",
    "init",
    "param",
    "property",
    "receiver",
    "set",
    "setparam",
    "where",
    "actual",
    "abstract",
    "annotation",
    "companion",
    "const",
    "crossinline",
    "data",
    "enum",
    "expect",
    "external",
    "final",
    "infix",
    "inline",
    "inner",
    "internal",
    "lateinit",
    "noinline",
    "open",
    "operator",
    "out",
    "override",
    "private",
    "protected",
    "public",
    "reified",
    "sealed",
    "suspend",
    "tailrec",
    "vararg",
    "value",
];
const C_KW: &[&str] = &[
    "auto",
    "break",
    "case",
    "char",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    "bool",
    "true",
    "false",
    "NULL",
    "nullptr",
    "alignas",
    "alignof",
    "and",
    "asm",
    "catch",
    "class",
    "constexpr",
    "consteval",
    "constinit",
    "const_cast",
    "decltype",
    "delete",
    "dynamic_cast",
    "explicit",
    "export",
    "friend",
    "mutable",
    "namespace",
    "new",
    "noexcept",
    "not",
    "operator",
    "or",
    "override",
    "final",
    "private",
    "protected",
    "public",
    "reinterpret_cast",
    "static_assert",
    "static_cast",
    "template",
    "this",
    "throw",
    "try",
    "typeid",
    "typename",
    "using",
    "virtual",
    "wchar_t",
    "char8_t",
    "char16_t",
    "char32_t",
    "co_await",
    "co_return",
    "co_yield",
    "concept",
    "requires",
    "size_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "ssize_t",
    "@interface",
    "@end",
    "@property",
    "self",
    "nil",
    "YES",
    "NO",
];
const JS_KW: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "of",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "abstract",
    "any",
    "as",
    "boolean",
    "declare",
    "enum",
    "implements",
    "interface",
    "keyof",
    "module",
    "namespace",
    "never",
    "number",
    "private",
    "protected",
    "public",
    "readonly",
    "string",
    "type",
    "unknown",
];
const GO_KW: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
    "true",
    "false",
    "nil",
    "iota",
    "string",
    "int",
    "int64",
    "int32",
    "uint",
    "uint64",
    "uint32",
    "byte",
    "rune",
    "bool",
    "error",
    "float64",
    "float32",
    "any",
];
const RUST_KW: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16",
    "i32", "i64", "i128", "isize", "f32", "f64", "bool", "char", "str",
];
const CS_KW: &[&str] = &[
    "abstract",
    "as",
    "base",
    "bool",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "checked",
    "class",
    "const",
    "continue",
    "decimal",
    "default",
    "delegate",
    "do",
    "double",
    "else",
    "enum",
    "event",
    "explicit",
    "extern",
    "false",
    "finally",
    "fixed",
    "float",
    "for",
    "foreach",
    "goto",
    "if",
    "implicit",
    "in",
    "int",
    "interface",
    "internal",
    "is",
    "lock",
    "long",
    "namespace",
    "new",
    "null",
    "object",
    "operator",
    "out",
    "override",
    "params",
    "private",
    "protected",
    "public",
    "readonly",
    "ref",
    "return",
    "sbyte",
    "sealed",
    "short",
    "sizeof",
    "static",
    "string",
    "struct",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "uint",
    "ulong",
    "unchecked",
    "unsafe",
    "ushort",
    "using",
    "var",
    "virtual",
    "void",
    "volatile",
    "while",
    "async",
    "await",
    "get",
    "set",
];
const SWIFT_KW: &[&str] = &[
    "associatedtype",
    "class",
    "deinit",
    "enum",
    "extension",
    "fileprivate",
    "func",
    "import",
    "init",
    "inout",
    "internal",
    "let",
    "open",
    "operator",
    "private",
    "protocol",
    "public",
    "static",
    "struct",
    "subscript",
    "typealias",
    "var",
    "break",
    "case",
    "continue",
    "default",
    "defer",
    "do",
    "else",
    "fallthrough",
    "for",
    "guard",
    "if",
    "in",
    "repeat",
    "return",
    "switch",
    "where",
    "while",
    "as",
    "catch",
    "false",
    "is",
    "nil",
    "self",
    "Self",
    "super",
    "throw",
    "throws",
    "true",
    "try",
    "async",
    "await",
    "override",
    "mutating",
    "weak",
];
const DART_KW: &[&str] = &[
    "abstract",
    "as",
    "assert",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "dynamic",
    "else",
    "enum",
    "export",
    "extends",
    "extension",
    "external",
    "factory",
    "false",
    "final",
    "finally",
    "for",
    "get",
    "if",
    "implements",
    "import",
    "in",
    "is",
    "late",
    "library",
    "mixin",
    "new",
    "null",
    "on",
    "operator",
    "part",
    "required",
    "rethrow",
    "return",
    "set",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typedef",
    "var",
    "void",
    "while",
    "with",
    "yield",
];
const AIDL_KW: &[&str] = &[
    "interface",
    "parcelable",
    "oneway",
    "in",
    "out",
    "inout",
    "package",
    "import",
    "const",
    "enum",
    "union",
    "boolean",
    "byte",
    "char",
    "int",
    "long",
    "float",
    "double",
    "void",
    "String",
    "IBinder",
    "List",
    "Map",
    "FileDescriptor",
    "ParcelFileDescriptor",
    "struct",
    "typedef",
    "safe_union",
    "vec",
    "handle",
    "memory",
    "bitfield",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "string",
    "bool",
    "generates",
    "syntax",
    "message",
    "repeated",
    "optional",
    "required",
    "option",
    "service",
    "rpc",
    "returns",
    "reserved",
    "extend",
    "oneof",
    "map",
    "stream",
    "bytes",
    "true",
    "false",
];
const BP_KW: &[&str] = &["true", "false"];
const PY_KW: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while",
    "with", "yield", "self", "cls", "match", "case",
];
const SH_KW: &[&str] = &[
    "if", "then", "else", "elif", "fi", "case", "esac", "for", "while", "until", "do", "done",
    "in", "function", "return", "local", "export", "readonly", "declare", "source", "exit", "set",
    "unset", "shift", "true", "false", "echo", "cd", "test",
];
const RC_KW: &[&str] = &[
    "on",
    "service",
    "import",
    "class",
    "user",
    "group",
    "capabilities",
    "oneshot",
    "disabled",
    "critical",
    "seclabel",
    "socket",
    "file",
    "setenv",
    "write",
    "chown",
    "chmod",
    "mkdir",
    "start",
    "stop",
    "restart",
    "exec",
    "exec_start",
    "trigger",
    "setprop",
    "property",
    "symlink",
    "mount",
    "insmod",
    "enable",
    "ioprio",
    "writepid",
    "task_profiles",
    "interface",
    "priority",
    "updatable",
    "onrestart",
    "shutdown",
    "rlimit",
    "override",
    "console",
    "class_start",
    "class_stop",
    "class_reset",
    "copy",
    "rm",
    "rmdir",
    "restorecon",
    "restorecon_recursive",
    "load_system_props",
    "wait",
    "wait_for_prop",
    "&&",
];
const MK_KW: &[&str] = &[
    "ifeq",
    "ifneq",
    "ifdef",
    "ifndef",
    "else",
    "endif",
    "include",
    "-include",
    "define",
    "endef",
    "export",
    "unexport",
    "override",
    "private",
    "vpath",
    "LOCAL_PATH",
    "CLEAR_VARS",
    "BUILD_SHARED_LIBRARY",
    "BUILD_STATIC_LIBRARY",
    "BUILD_EXECUTABLE",
    "BUILD_PACKAGE",
    "BUILD_PREBUILT",
    "BUILD_JAVA_LIBRARY",
];
const CMAKE_KW: &[&str] = &[
    "if",
    "else",
    "elseif",
    "endif",
    "foreach",
    "endforeach",
    "while",
    "endwhile",
    "function",
    "endfunction",
    "macro",
    "endmacro",
    "set",
    "unset",
    "project",
    "add_executable",
    "add_library",
    "target_link_libraries",
    "target_include_directories",
    "include_directories",
    "find_package",
    "option",
    "message",
    "return",
];
const YAML_KW: &[&str] = &[
    "true", "false", "null", "yes", "no", "on", "off", "True", "False", "None",
];
const RUBY_KW: &[&str] = &[
    "alias", "and", "begin", "break", "case", "class", "def", "defined?", "do", "else", "elsif",
    "end", "ensure", "false", "for", "if", "in", "module", "next", "nil", "not", "or", "redo",
    "rescue", "retry", "return", "self", "super", "then", "true", "undef", "unless", "until",
    "when", "while", "yield", "require",
];
const SQL_KW: &[&str] = &[
    "select",
    "from",
    "where",
    "insert",
    "into",
    "values",
    "update",
    "set",
    "delete",
    "create",
    "table",
    "drop",
    "alter",
    "index",
    "on",
    "and",
    "or",
    "not",
    "null",
    "primary",
    "key",
    "foreign",
    "references",
    "join",
    "left",
    "right",
    "inner",
    "outer",
    "group",
    "by",
    "order",
    "having",
    "limit",
    "as",
    "distinct",
    "union",
    "all",
    "case",
    "when",
    "then",
    "else",
    "end",
    "integer",
    "text",
    "real",
    "blob",
    "default",
    "unique",
    "exists",
    "if",
];
const LUA_KW: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];
const JAVA_TYPES: &[&str] = &[
    "String", "Object", "Integer", "Long", "Boolean", "List", "Map", "Set", "Unit", "Any", "Int",
];

const fn lang(family: Family, keywords: &'static [&'static str]) -> Lang {
    Lang {
        family,
        keywords,
        types: &[],
        triple: false,
        single_quote_strings: false,
        preprocessor: false,
        annotations: false,
        slash_comments: matches!(family, Family::CLike | Family::Json),
        hash_comments: matches!(family, Family::Hash),
        dash_comments: matches!(family, Family::Sql),
    }
}

impl Lang {
    /// Braces, brackets and parentheses nest (C, Java, Kotlin, Android.bp…).
    pub fn c_like(&self) -> bool {
        self.family == Family::CLike
    }

    /// `#if` / `#define` lines (C, C++, Objective-C).
    pub fn preprocessor(&self) -> bool {
        self.preprocessor
    }
}

/// Pick a language from a file path, or `None` for plain text.
pub fn detect(path: &str) -> Option<Lang> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let mut l = match (lower.as_str(), ext) {
        ("makefile" | "gnumakefile", _) | (_, "mk" | "mak") => lang(Family::Hash, MK_KW),
        ("cmakelists.txt", _) | (_, "cmake") => lang(Family::Hash, CMAKE_KW),
        ("dockerfile", _) => lang(Family::Hash, SH_KW),
        ("build" | "workspace" | "build.bazel" | "workspace.bazel", _)
        | (_, "bzl" | "star" | "gn" | "gni") => Lang {
            triple: true,
            single_quote_strings: true,
            ..lang(Family::Hash, PY_KW)
        },
        (_, "java") => Lang {
            annotations: true,
            types: JAVA_TYPES,
            triple: true,
            ..lang(Family::CLike, JAVA_KW)
        },
        (_, "kt" | "kts") => Lang {
            annotations: true,
            types: JAVA_TYPES,
            triple: true,
            ..lang(Family::CLike, KOTLIN_KW)
        },
        (_, "groovy" | "gradle") => Lang {
            annotations: true,
            triple: true,
            single_quote_strings: true,
            ..lang(Family::CLike, JAVA_KW)
        },
        (_, "scala") => Lang {
            annotations: true,
            triple: true,
            ..lang(Family::CLike, JAVA_KW)
        },
        (
            _,
            "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "inl" | "ipp" | "m" | "mm"
            | "cu" | "glsl" | "vert" | "frag" | "rs.in",
        ) => Lang {
            preprocessor: true,
            ..lang(Family::CLike, C_KW)
        },
        (_, "aidl" | "hal" | "proto" | "fidl" | "thrift") => Lang {
            annotations: true,
            ..lang(Family::CLike, AIDL_KW)
        },
        (_, "bp") => lang(Family::CLike, BP_KW),
        (_, "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts") => Lang {
            annotations: true,
            single_quote_strings: true,
            ..lang(Family::CLike, JS_KW)
        },
        (_, "go") => lang(Family::CLike, GO_KW),
        (_, "rs") => lang(Family::CLike, RUST_KW),
        (_, "cs") => lang(Family::CLike, CS_KW),
        (_, "swift") => Lang {
            annotations: true,
            triple: true,
            ..lang(Family::CLike, SWIFT_KW)
        },
        (_, "dart") => Lang {
            annotations: true,
            single_quote_strings: true,
            triple: true,
            ..lang(Family::CLike, DART_KW)
        },
        (_, "php") => Lang {
            single_quote_strings: true,
            hash_comments: true,
            ..lang(Family::CLike, JS_KW)
        },
        (_, "py" | "pyi" | "pyw") => Lang {
            annotations: true,
            triple: true,
            single_quote_strings: true,
            ..lang(Family::Hash, PY_KW)
        },
        (_, "sh" | "bash" | "zsh" | "ksh" | "envsetup" | "bashrc" | "profile") => Lang {
            single_quote_strings: true,
            ..lang(Family::Hash, SH_KW)
        },
        (_, "rc") => lang(Family::Hash, RC_KW),
        (_, "rb" | "rake" | "gemspec") => Lang {
            single_quote_strings: true,
            ..lang(Family::Hash, RUBY_KW)
        },
        (_, "pl" | "pm") => Lang {
            single_quote_strings: true,
            ..lang(Family::Hash, SH_KW)
        },
        (_, "yaml" | "yml") => Lang {
            single_quote_strings: true,
            ..lang(Family::Hash, YAML_KW)
        },
        (
            _,
            "toml" | "ini" | "cfg" | "conf" | "properties" | "prop" | "te" | "gitignore"
            | "gitattributes" | "editorconfig",
        ) => Lang {
            single_quote_strings: true,
            ..lang(Family::Hash, YAML_KW)
        },
        (
            _,
            "xml" | "html" | "htm" | "xhtml" | "svg" | "xsd" | "xsl" | "plist" | "vue"
            | "storyboard" | "xib",
        ) => lang(Family::Xml, &[]),
        (_, "json" | "jsonc" | "json5" | "arb") => lang(Family::Json, &["true", "false", "null"]),
        (_, "md" | "markdown") => lang(Family::Markdown, &[]),
        (_, "sql") => Lang {
            single_quote_strings: true,
            ..lang(Family::Sql, SQL_KW)
        },
        (_, "lua") => Lang {
            single_quote_strings: true,
            dash_comments: true,
            ..lang(Family::Sql, LUA_KW)
        },
        _ => {
            // SELinux policy files and other well-known names.
            if lower.ends_with("_contexts") || lower == "file_contexts" || lower == "sepolicy" {
                lang(Family::Hash, &[])
            } else {
                return None;
            }
        }
    };
    if l.family == Family::Plain {
        l.slash_comments = false;
    }
    Some(l)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum State {
    #[default]
    Normal,
    BlockComment,
    /// Inside a `"""` / `'''` string.
    Triple(u8),
    XmlComment,
    /// Between `<tag` and `>`.
    XmlTag,
    /// Inside a fenced code block in Markdown.
    Fence,
}

/// Highlighter for one side of a diff: feed lines in file order.
pub struct Highlighter {
    lang: Lang,
    state: State,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

impl Highlighter {
    pub fn new(lang: Lang) -> Self {
        Highlighter {
            lang,
            state: State::Normal,
        }
    }

    /// Token spans of one line (byte ranges, sorted, non-overlapping).
    pub fn line(&mut self, line: &str) -> Spans {
        let mut out = Vec::new();
        match self.lang.family {
            Family::Xml => self.xml_line(line, &mut out),
            Family::Markdown => self.md_line(line, &mut out),
            _ => self.code_line(line, &mut out),
        }
        out
    }

    fn code_line(&mut self, line: &str, out: &mut Spans) {
        let l = self.lang;
        let b = line.as_bytes();
        let n = b.len();
        let mut i = 0;
        let starts = |i: usize, p: &str| line[i..].starts_with(p);

        // Continue a construct from the previous line.
        match self.state {
            State::BlockComment => match line.find("*/") {
                Some(e) => {
                    out.push((0..e + 2, Tok::Comment));
                    i = e + 2;
                    self.state = State::Normal;
                }
                None => {
                    out.push((0..n, Tok::Comment));
                    return;
                }
            },
            State::Triple(q) => {
                let pat = if q == b'\'' { "'''" } else { "\"\"\"" };
                match line.find(pat) {
                    Some(e) => {
                        out.push((0..e + 3, Tok::String));
                        i = e + 3;
                        self.state = State::Normal;
                    }
                    None => {
                        out.push((0..n, Tok::String));
                        return;
                    }
                }
            }
            _ => {}
        }

        // C preprocessor lines.
        if l.preprocessor && i == 0 {
            let t = line.trim_start();
            if t.starts_with('#') {
                let start = n - t.len();
                // `#` + optional spaces + directive name.
                let after = &t[1..];
                let ws = after.len() - after.trim_start().len();
                let word = after[ws..]
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .unwrap_or(after.len() - ws);
                let word_end = start + 1 + ws + word;
                out.push((start..word_end, Tok::Annotation));
                i = word_end;
                // `#include <path>` reads as a string.
                let rest = line[i..].trim_start();
                if rest.starts_with('<') {
                    if let Some(e) = rest.find('>') {
                        let s0 = n - rest.len();
                        out.push((s0..s0 + e + 1, Tok::String));
                        i = s0 + e + 1;
                    }
                }
            }
        }

        let mut prev_word: Option<(usize, usize)> = None;
        while i < n {
            let c = line[i..].chars().next().unwrap();
            let cl = c.len_utf8();
            if c.is_whitespace() {
                i += cl;
                continue;
            }
            // comments
            if (l.slash_comments && starts(i, "//"))
                || (l.hash_comments
                    && c == '#'
                    && !(l.family == Family::Hash && i > 0 && b[i - 1] == b'$'))
                || (l.dash_comments && starts(i, "--"))
            {
                out.push((i..n, Tok::Comment));
                return;
            }
            if l.slash_comments && starts(i, "/*") {
                match line[i + 2..].find("*/") {
                    Some(e) => {
                        let end = i + 2 + e + 2;
                        out.push((i..end, Tok::Comment));
                        i = end;
                        continue;
                    }
                    None => {
                        out.push((i..n, Tok::Comment));
                        self.state = State::BlockComment;
                        return;
                    }
                }
            }
            // strings
            if c == '"'
                || c == '`'
                || (c == '\'' && (l.single_quote_strings || l.family == Family::CLike))
            {
                if l.triple
                    && (starts(i, "\"\"\"")
                        || (c == '\'' && l.single_quote_strings && starts(i, "'''")))
                {
                    let pat = &line[i..i + 3];
                    match line[i + 3..].find(pat) {
                        Some(e) => {
                            let end = i + 3 + e + 3;
                            out.push((i..end, Tok::String));
                            i = end;
                        }
                        None => {
                            out.push((i..n, Tok::String));
                            self.state = State::Triple(c as u8);
                            return;
                        }
                    }
                    continue;
                }
                // A lone apostrophe in Rust lifetimes ('a) is not a string.
                let mut j = i + 1;
                let mut closed = false;
                while j < n {
                    if b[j] == b'\\' {
                        j += 2;
                        continue;
                    }
                    if b[j] == c as u8 {
                        closed = true;
                        j += 1;
                        break;
                    }
                    j += 1;
                }
                let j = j.min(n);
                if c == '\'' && !closed && l.family == Family::CLike {
                    i += 1;
                    continue;
                }
                let is_key = l.family == Family::Json && line[j..].trim_start().starts_with(':');
                out.push((i..j, if is_key { Tok::Key } else { Tok::String }));
                i = j;
                continue;
            }
            // annotations / decorators
            if c == '@' && l.annotations {
                let mut j = i + 1;
                while j < n {
                    let ch = line[j..].chars().next().unwrap();
                    if is_ident(ch) || ch == '.' {
                        j += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if j > i + 1 {
                    out.push((i..j, Tok::Annotation));
                    i = j;
                    continue;
                }
            }
            // numbers
            if c.is_ascii_digit() && prev_word.map_or(true, |(_, e)| e != i) {
                let mut j = i + 1;
                while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'.' || b[j] == b'_') {
                    j += 1;
                }
                out.push((i..j, Tok::Number));
                i = j;
                continue;
            }
            // shell / make variables
            if c == '$' && l.family == Family::Hash {
                let mut j = i + 1;
                if j < n && (b[j] == b'{' || b[j] == b'(') {
                    let close = if b[j] == b'{' { b'}' } else { b')' };
                    while j < n && b[j] != close {
                        j += 1;
                    }
                    j = (j + 1).min(n);
                } else {
                    while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                        j += 1;
                    }
                }
                if j > i + 1 {
                    out.push((i..j, Tok::Constant));
                    i = j;
                    continue;
                }
            }
            // identifiers
            if is_ident_start(c) {
                let mut j = i + cl;
                while j < n {
                    let ch = line[j..].chars().next().unwrap();
                    if is_ident(ch) || (ch == '?' && l.family == Family::Hash && j + 1 == n) {
                        j += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let word = &line[i..j];
                let next = line[j..].trim_start();
                let tok = if l.keywords.contains(&word) {
                    Some(Tok::Keyword)
                } else if l.family == Family::Hash
                    && next.starts_with(':')
                    && line[..i].trim().is_empty()
                    && !l.keywords.is_empty()
                    && l.keywords == YAML_KW
                {
                    Some(Tok::Key)
                } else if l.family == Family::CLike && l.keywords == BP_KW && next.starts_with(':')
                {
                    // Soong: `srcs: [...]`
                    Some(Tok::Key)
                } else if next.starts_with('(') && l.family != Family::Json {
                    Some(Tok::Function)
                } else if word.len() > 1
                    && word.chars().any(|ch| ch.is_ascii_uppercase())
                    && !word.chars().any(|ch| ch.is_lowercase())
                {
                    Some(Tok::Constant)
                } else if l.types.contains(&word) {
                    Some(Tok::Type)
                } else {
                    None
                };
                if let Some(t) = tok {
                    out.push((i..j, t));
                }
                prev_word = Some((i, j));
                i = j;
                continue;
            }
            i += cl;
        }
    }

    fn xml_line(&mut self, line: &str, out: &mut Spans) {
        let b = line.as_bytes();
        let n = b.len();
        let mut i = 0;
        while i < n {
            match self.state {
                State::XmlComment => match line[i..].find("-->") {
                    Some(e) => {
                        out.push((i..i + e + 3, Tok::Comment));
                        i += e + 3;
                        self.state = State::Normal;
                    }
                    None => {
                        out.push((i..n, Tok::Comment));
                        return;
                    }
                },
                State::XmlTag => {
                    let c = b[i];
                    if c == b'>'
                        || (c == b'/' && i + 1 < n && b[i + 1] == b'>')
                        || (c == b'?' && i + 1 < n && b[i + 1] == b'>')
                    {
                        let end = if c == b'>' { i + 1 } else { i + 2 };
                        out.push((i..end, Tok::Tag));
                        i = end;
                        self.state = State::Normal;
                    } else if c == b'"' || c == b'\'' {
                        let mut j = i + 1;
                        while j < n && b[j] != c {
                            j += 1;
                        }
                        let j = (j + 1).min(n);
                        out.push((i..j, Tok::String));
                        i = j;
                    } else if c.is_ascii_alphabetic() || c == b'_' || c == b':' {
                        let mut j = i;
                        while j < n
                            && (b[j].is_ascii_alphanumeric()
                                || matches!(b[j], b'_' | b':' | b'-' | b'.'))
                        {
                            j += 1;
                        }
                        // android:layout_width — namespace prefix in the attribute color too.
                        out.push((i..j, Tok::Attr));
                        i = j;
                    } else {
                        i += line[i..].chars().next().map_or(1, |c| c.len_utf8());
                    }
                }
                _ => {
                    if line[i..].starts_with("<!--") {
                        self.state = State::XmlComment;
                        out.push((i..i + 4, Tok::Comment));
                        i += 4;
                        continue;
                    }
                    if b[i] == b'<' {
                        let mut j = i + 1;
                        if j < n && (b[j] == b'/' || b[j] == b'?' || b[j] == b'!') {
                            j += 1;
                        }
                        while j < n
                            && (b[j].is_ascii_alphanumeric()
                                || matches!(b[j], b'_' | b':' | b'-' | b'.'))
                        {
                            j += 1;
                        }
                        out.push((i..j, Tok::Tag));
                        i = j;
                        self.state = State::XmlTag;
                        continue;
                    }
                    if b[i] == b'&' {
                        if let Some(e) = line[i..].find(';').filter(|e| *e < 12) {
                            out.push((i..i + e + 1, Tok::Constant));
                            i += e + 1;
                            continue;
                        }
                    }
                    i += line[i..].chars().next().map_or(1, |c| c.len_utf8());
                }
            }
        }
    }

    fn md_line(&mut self, line: &str, out: &mut Spans) {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            self.state = if self.state == State::Fence {
                State::Normal
            } else {
                State::Fence
            };
            out.push((0..line.len(), Tok::Comment));
            return;
        }
        if self.state == State::Fence {
            out.push((0..line.len(), Tok::String));
            return;
        }
        if t.starts_with('#') {
            out.push((0..line.len(), Tok::Keyword));
            return;
        }
        let b = line.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'`' {
                if let Some(e) = line[i + 1..].find('`') {
                    out.push((i..i + e + 2, Tok::String));
                    i += e + 2;
                    continue;
                }
            }
            if b[i] == b'[' {
                if let Some(e) = line[i..].find("](") {
                    out.push((i..i + e + 1, Tok::Function));
                    i += e + 1;
                    continue;
                }
            }
            i += 1;
        }
    }
}

/// Combine syntax spans with search marks into the sorted, non-overlapping highlight
/// list that `StyledText` expects.
pub fn merge(
    len: usize,
    syntax: &[(Range<usize>, Tok)],
    marks: &[(Range<usize>, bool)],
) -> Vec<(Range<usize>, HighlightStyle)> {
    if marks.is_empty() {
        return syntax
            .iter()
            .filter(|(r, _)| r.end <= len && r.start < r.end)
            .map(|(r, t)| (r.clone(), t.style()))
            .collect();
    }
    let mut cuts: Vec<usize> = vec![0, len];
    for (r, _) in syntax {
        cuts.push(r.start.min(len));
        cuts.push(r.end.min(len));
    }
    for (r, _) in marks {
        cuts.push(r.start.min(len));
        cuts.push(r.end.min(len));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        let (a, z) = (w[0], w[1]);
        if a >= z {
            continue;
        }
        let tok = syntax
            .iter()
            .find(|(r, _)| r.start <= a && z <= r.end)
            .map(|(_, t)| *t);
        let mark = marks
            .iter()
            .find(|(r, _)| r.start <= a && z <= r.end)
            .map(|(_, cur)| *cur);
        if tok.is_none() && mark.is_none() {
            continue;
        }
        let mut style = tok.map(|t| t.style()).unwrap_or_default();
        if let Some(current) = mark {
            style.background_color = Some(if current {
                rgb(0xe8a33d).into()
            } else {
                rgb(0x5b4a1f).into()
            });
            if current {
                style.color = Some(rgb(0x1e1f22).into());
            }
        }
        out.push((a..z, style));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(path: &str, lines: &[&str]) -> Vec<Vec<(String, Tok)>> {
        let mut h = Highlighter::new(detect(path).unwrap());
        lines
            .iter()
            .map(|l| {
                h.line(l)
                    .into_iter()
                    .map(|(r, t)| (l[r].to_string(), t))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn java() {
        let t = toks(
            "A.java",
            &[
                "@Override public void run() { int x = 42; // hi",
                "/* a",
                " b */ String s = \"x\\\"y\";",
            ],
        );
        assert!(t[0].contains(&("@Override".into(), Tok::Annotation)));
        assert!(t[0].contains(&("public".into(), Tok::Keyword)));
        assert!(t[0].contains(&("run".into(), Tok::Function)));
        assert!(t[0].contains(&("42".into(), Tok::Number)));
        assert!(t[0].contains(&("// hi".into(), Tok::Comment)));
        assert_eq!(t[1], vec![("/* a".into(), Tok::Comment)]);
        assert!(t[2].contains(&(" b */".into(), Tok::Comment)));
        assert!(t[2].contains(&("\"x\\\"y\"".into(), Tok::String)));
    }

    #[test]
    fn xml_multiline_tag() {
        let t = toks(
            "a.xml",
            &[
                "<LinearLayout",
                "    android:id=\"@+id/x\"/>",
                "<!-- c -->text",
            ],
        );
        assert_eq!(t[0], vec![("<LinearLayout".into(), Tok::Tag)]);
        assert!(t[1].contains(&("android:id".into(), Tok::Attr)));
        assert!(t[1].contains(&("\"@+id/x\"".into(), Tok::String)));
        assert!(t[1].contains(&("/>".into(), Tok::Tag)));
        assert!(t[2].iter().any(|(_, k)| *k == Tok::Comment));
    }

    #[test]
    fn python_triple_and_bp() {
        let t = toks("x.py", &["def f():", "    s = \"\"\"a", "b\"\"\" # c"]);
        assert!(t[0].contains(&("def".into(), Tok::Keyword)));
        assert_eq!(t[1].last().unwrap().1, Tok::String);
        assert_eq!(t[2][0], ("b\"\"\"".into(), Tok::String));
        assert!(t[2].contains(&("# c".into(), Tok::Comment)));
        let b = toks("Android.bp", &["    srcs: [\"a.java\"], // x"]);
        assert!(b[0].contains(&("srcs".into(), Tok::Key)));
    }

    #[test]
    fn merge_marks() {
        let syn = vec![(0..6, Tok::Keyword)];
        let m = merge(10, &syn, &[(4..8, true)]);
        let ranges: Vec<_> = m.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![0..4, 4..6, 6..8]);
    }
}
