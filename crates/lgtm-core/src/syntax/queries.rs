//! Symbol queries, and highlight queries the grammar crates don't ship in our capture names.

pub(super) const RUST_SYMBOLS: &str = r#"
(function_item name: (identifier) @name) @symbol
(struct_item name: (type_identifier) @name) @symbol
(enum_item name: (type_identifier) @name) @symbol
(union_item name: (type_identifier) @name) @symbol
(trait_item name: (type_identifier) @name) @symbol
(impl_item type: [
  (type_identifier) @name
  (scoped_type_identifier name: (type_identifier) @name)
  (generic_type type: [
    (type_identifier) @name
    (scoped_type_identifier name: (type_identifier) @name)
  ])
  (reference_type) @name
  (pointer_type) @name
  (tuple_type) @name
  (unit_type) @name
  (array_type) @name
  (function_type) @name
  (dynamic_type) @name
  (primitive_type) @name
  (bounded_type) @name
  (never_type) @name
  (macro_invocation) @name
]) @symbol
(mod_item name: (identifier) @name) @symbol
(macro_definition name: (identifier) @name) @symbol
"#;

pub(super) const PYTHON_SYMBOLS: &str = r#"
(function_definition name: (identifier) @name) @symbol
(class_definition name: (identifier) @name) @symbol
"#;

pub(super) const JS_SYMBOLS: &str = r#"
(function_declaration name: (identifier) @name) @symbol
(generator_function_declaration name: (identifier) @name) @symbol
(class_declaration name: (_) @name) @symbol
(method_definition name: (_) @name) @symbol
(lexical_declaration
  (variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)])) @symbol
"#;

pub(super) const TS_SYMBOLS: &str = r#"
(interface_declaration name: (_) @name) @symbol
(abstract_class_declaration name: (_) @name) @symbol
(enum_declaration name: (_) @name) @symbol
(type_alias_declaration name: (_) @name) @symbol
(internal_module name: (_) @name) @symbol
"#;

pub(super) const GO_SYMBOLS: &str = r#"
(function_declaration name: (identifier) @name) @symbol
(method_declaration name: (field_identifier) @name) @symbol
((type_declaration [
  (type_spec name: (type_identifier) @name)
  (type_alias name: (type_identifier) @name)
]) @symbol
  (#not-match? @symbol "^type\\s*\\("))
(type_declaration "(" [
  (type_spec name: (type_identifier) @name)
  (type_alias name: (type_identifier) @name)
] @symbol)
"#;

pub(super) const SWIFT_SYMBOLS: &str = r#"
(class_declaration name: (_) @name) @symbol
(protocol_declaration name: (_) @name) @symbol
(function_declaration name: (_) @name) @symbol
(protocol_function_declaration name: (_) @name) @symbol
(init_declaration "init" @name) @symbol
(deinit_declaration "deinit" @name) @symbol
(subscript_declaration "subscript" @name) @symbol
"#;

/// The crate's queries use nvim's capture names (`text.title`), which match none of ours.
pub(super) const MD_BLOCK_HIGHLIGHTS: &str = r#"
(atx_heading (inline) @tag)
(setext_heading (paragraph) @tag)
[
  (atx_h1_marker) (atx_h2_marker) (atx_h3_marker) (atx_h4_marker) (atx_h5_marker)
  (atx_h6_marker) (setext_h1_underline) (setext_h2_underline) (thematic_break)
  (block_quote_marker) (fenced_code_block_delimiter)
] @punctuation
[
  (list_marker_plus) (list_marker_minus) (list_marker_star) (list_marker_dot)
  (list_marker_parenthesis)
] @operator
(info_string) @label
(indented_code_block) @string
[(link_destination) (link_title)] @string
(link_label) @label
(backslash_escape) @escape
"#;

pub(super) const MD_INLINE_HIGHLIGHTS: &str = r#"
(code_span) @string
[(emphasis_delimiter) (code_span_delimiter)] @punctuation
(emphasis) @variable.parameter
(strong_emphasis) @keyword
[(link_destination) (uri_autolink) (link_title)] @string
[(link_text) (image_description)] @function
(link_label) @label
[(backslash_escape) (hard_line_break)] @escape
"#;

/// The crate's injections, but with `include-children` on inline text, without which the
/// inline grammar never highlights anything.
pub(super) const MD_INJECTIONS: &str = r#"
(fenced_code_block
  (info_string (language) @injection.language)
  (code_fence_content) @injection.content)
((minus_metadata) @injection.content (#set! injection.language "yaml"))
((plus_metadata) @injection.content (#set! injection.language "toml"))
((inline) @injection.content
  (#set! injection.language "markdown_inline")
  (#set! injection.include-children))
"#;

/// The crate ships no queries. Earlier patterns win where two match the same node.
pub(super) const HCL_HIGHLIGHTS: &str = r#"
(comment) @comment
(block . (identifier) @type)
(attribute . (identifier) @property)
(object_elem key: (expression (variable_expr (identifier) @property)))
(get_attr (identifier) @property)
(function_call . (identifier) @function)
((variable_expr (identifier) @variable.builtin)
  (#any-of? @variable.builtin
    "var" "local" "data" "module" "each" "count" "self" "path" "terraform"))
(for_intro (identifier) @variable.parameter)
(template_for_start (identifier) @variable.parameter)
[(string_lit) (template_literal) (quoted_template_start) (quoted_template_end)] @string
(heredoc_template (template_literal) @string)
[(heredoc_start) (heredoc_identifier)] @punctuation
(numeric_lit) @number
[(bool_lit) (null_lit)] @constant
["if" "else" "endif" "for" "endfor" "in"] @keyword
[
  (template_interpolation_start) (template_interpolation_end)
  (template_directive_start) (template_directive_end) (strip_marker)
] @escape
[
  "!" "*" "/" "%" "+" "-" ">" ">=" "<" "<=" "==" "!=" "&&" "||" "?" ":" "=" "=>"
  (ellipsis)
] @operator
["." ".*" "[*]" "," "{" "}" "[" "]" "(" ")"] @punctuation
"#;

pub(super) const SHELL_SYMBOLS: &str = r#"
(function_definition name: (word) @name) @symbol
"#;

/// Sections, keyed by their heading. A section runs to the next heading of its level or above.
/// The grammar only opens sections at ATX headings, so a setext heading names a section only
/// when it starts one, like a document's leading title.
pub(super) const MD_SYMBOLS: &str = r#"
(section (atx_heading heading_content: (inline) @name)) @symbol
(section . (setext_heading heading_content: (paragraph (inline) @name))) @symbol
"#;

/// Keys holding an object or array. Keys with plain values would bury the outline.
pub(super) const JSON_SYMBOLS: &str = r#"
(pair key: (string (string_content) @name) value: [(object) (array)]) @symbol
"#;

pub(super) const YAML_SYMBOLS: &str = r#"
(block_mapping_pair key: (_) @name value: (block_node)) @symbol
"#;

pub(super) const TOML_SYMBOLS: &str = r#"
(table [(bare_key) (dotted_key) (quoted_key)] @name) @symbol
(table_array_element [(bare_key) (dotted_key) (quoted_key)] @name) @symbol
"#;

pub(super) const CSS_SYMBOLS: &str = r#"
(rule_set (selectors) @name) @symbol
(keyframes_statement (keyframes_name) @name) @symbol
"#;

pub(super) const SCSS_SYMBOLS: &str = r#"
(rule_set (selectors) @name) @symbol
(keyframes_statement (keyframes_name) @name) @symbol
(mixin_statement name: (identifier) @name) @symbol
(function_statement name: (identifier) @name) @symbol
"#;

/// Elements with an `id`, named by it, and script and style blocks.
pub(super) const HTML_SYMBOLS: &str = r#"
(element
  (start_tag
    (attribute
      (attribute_name) @_attr
      (quoted_attribute_value (attribute_value) @name)))
  (#eq? @_attr "id")) @symbol
(script_element (start_tag (tag_name) @name)) @symbol
(style_element (start_tag (tag_name) @name)) @symbol
"#;

pub(super) const SQL_SYMBOLS: &str = r#"
(create_table (object_reference name: (identifier) @name)) @symbol
(create_view (object_reference name: (identifier) @name)) @symbol
(create_materialized_view (object_reference name: (identifier) @name)) @symbol
(create_function (object_reference name: (identifier) @name)) @symbol
"#;

pub(super) const MAKE_SYMBOLS: &str = r#"
(rule (targets) @name) @symbol
(define_directive name: (word) @name) @symbol
"#;

pub(super) const JUST_HIGHLIGHTS: &str = include_str!("../../grammars/just/highlights.scm");

pub(super) const JUST_SYMBOLS: &str = r#"
(recipe name: (identifier) @name) @symbol
"#;

pub(super) const GORP_HIGHLIGHTS: &str = include_str!("../../grammars/gorp/queries/highlights.scm");

pub(super) const GORP_SYMBOLS: &str = r#"
(module name: (identifier) @name) @symbol
(type_definition name: (type_identifier) @name) @symbol
(component name: (type_identifier) @name) @symbol
(method name: (identifier) @name) @symbol
"#;

const ROC_VENDORED: &str = include_str!("../../grammars/roc/queries/highlights.scm");

/// Roc's query, with its Helix names renamed to the classes we color.
pub(super) fn roc_highlights() -> String {
    ROC_VENDORED
        .replace("@namespace", "@module")
        .replace("@variable.other.member", "@property")
}

pub(super) const ROC_SYMBOLS: &str = r#"
(file (value_declaration (decl_left (identifier_pattern (identifier) @name))) @symbol)
(nominal_methods (value_declaration (decl_left (identifier_pattern (identifier) @name))) @symbol)
(file (alias_type_def (apply_type (concrete_type) @name)) @symbol)
(file (opaque_type_def (apply_type (concrete_type) @name)) @symbol)
(file (nominal_type_def (apply_type (concrete_type) @name)) @symbol)
"#;

/// Commit messages: the grammar's own query captures twice, which tree-sitter-highlight
/// can't take, and names classes we don't color.
pub(super) const COMMIT_HIGHLIGHTS: &str = r#"
(comment) @comment
(generated_comment) @comment
(scissor) @comment
(subject) @tag
(subject (subject_prefix) @function)
(prefix (type) @keyword)
(prefix (scope) @variable.parameter)
(prefix ["(" ")" ":"] @punctuation)
(prefix "!" @punctuation)
(branch) @string
(change) @keyword
(filepath) @string
(arrow) @punctuation
(trailer (token) @label)
(breaking_change (token) @keyword)
"#;

/// Ini files and configs like `.gitconfig` and `.env`.
pub(super) const INI_HIGHLIGHTS: &str = r#"
(section_name (text) @type)
(comment) @comment
["[" "]"] @punctuation
"=" @operator
(setting (setting_name) @property)
(setting (setting_value) @string)
"#;

/// Rust's highlights, colored the way VS Code's Dark+ colors them with rust-analyzer:
/// declaration keywords apart from control flow, named constants and enum variants apart
/// from types, module paths, and every other name as a variable. Later patterns win, so
/// the catch-all goes before the grammar's and the rest after.
pub(super) fn rust_highlights() -> String {
    [RUST_FIRST, tree_sitter_rust::HIGHLIGHTS_QUERY, RUST_LAST].concat()
}

const RUST_FIRST: &str = r#"
(identifier) @variable
"#;

const RUST_LAST: &str = r#"
["fn" "let" "pub" "struct" "enum" "trait" "impl" "type" "const" "static" "mod" "use"
 "extern" "unsafe" "dyn" "ref" "move" "as" "async" "where" "union" "macro_rules!"] @keyword.decl
(mutable_specifier) @keyword.decl
(crate) @keyword.decl
(super) @keyword.decl
(boolean_literal) @constant.language

(scoped_identifier path: (identifier) @module)
(scoped_type_identifier path: (identifier) @module)
(scoped_use_list path: (identifier) @module)
(scoped_identifier path: (scoped_identifier name: (identifier) @module))
(use_declaration argument: (identifier) @module)
(use_list (identifier) @module)
(use_declaration argument: (scoped_identifier name: (identifier) @module))

((identifier) @constant.named (#match? @constant.named "^[A-Z]"))

((scoped_identifier path: (identifier) @type) (#match? @type "^[A-Z]"))
((scoped_type_identifier path: (identifier) @type) (#match? @type "^[A-Z]"))
((scoped_identifier path: (scoped_identifier name: (identifier) @type)) (#match? @type "^[A-Z]"))
((use_list (identifier) @type) (#match? @type "^[A-Z]"))
((use_declaration argument: (scoped_identifier name: (identifier) @type))
 (#match? @type "^[A-Z]"))
"#;

/// What JavaScript and TypeScript highlights end with, to color the way VS Code's Dark+
/// does: declaration and operator keywords apart from control flow, named constants apart
/// from classes, and a template's `${` `}`.
pub(super) const JS_LAST: &str = r#"
["const" "let" "var" "function" "class" "new" "typeof" "instanceof" "void" "delete" "async"
 "static" "get" "set" "extends" "in" "of"] @keyword.decl
[(true) (false) (null) (undefined)] @constant.language
((identifier) @type (#match? @type "^[A-Z]"))
([(identifier) (shorthand_property_identifier) (shorthand_property_identifier_pattern)]
 @constant.named (#match? @constant.named "^[A-Z_][A-Z\\d_]+$"))
(template_substitution "${" @format "}" @format)
"#;

pub(super) const TS_LAST: &str = r#"
["abstract" "declare" "enum" "implements" "interface" "keyof" "namespace" "private"
 "protected" "public" "type" "readonly" "override" "satisfies"] @keyword.decl
"#;

/// What Python's highlights end with, the same way: and an f-string's `{` `}`.
pub(super) const PYTHON_LAST: &str = r#"
["def" "class" "lambda" "global" "nonlocal" "async" "and" "or" "not" "in" "is" "is not"
 "not in"] @keyword.decl
[(none) (true) (false)] @constant.language
((identifier) @type (#match? @type "^[A-Z]"))
((identifier) @constant.named (#match? @constant.named "^[A-Z][A-Z\\d_]+$"))
(interpolation "{" @format "}" @format)
(interpolation (type_conversion) @format)
(interpolation (format_specifier) @format)
"#;

/// What Go's highlights end with, the same way.
pub(super) const GO_LAST: &str = r#"
["chan" "const" "func" "interface" "map" "package" "struct" "type" "var"] @keyword.decl
[(true) (false) (nil) (iota)] @constant.language
"#;
