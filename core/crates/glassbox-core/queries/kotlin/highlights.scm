; Kotlin highlight query for tree-sitter-kotlin-ng (which ships none).
; Later patterns take precedence in tree-sitter-highlight, so general rules come first.

(identifier) @variable

(user_type (identifier) @type)
(type_alias type: (identifier) @type)
(class_declaration name: (identifier) @type)
(object_declaration name: (identifier) @type)

(function_declaration name: (identifier) @function)
(call_expression (expression (primary_expression (identifier) @function.call)))
(call_expression (expression (navigation_expression (identifier) @function.method)))

(parameter (identifier) @variable.parameter)
(class_parameter (identifier) @variable.parameter)

(package_header (qualified_identifier) @module)
(import (qualified_identifier) @module)

(annotation) @attribute
(label) @label

[
  (string_literal)
  (multiline_string_literal)
  (character_literal)
] @string
(escape_sequence) @string.escape
(interpolation ["${" "$" "}"] @punctuation.special)

[(number_literal) (float_literal)] @number

[(line_comment) (block_comment)] @comment
(shebang) @comment

[
  "package" "import" "class" "interface" "object" "fun" "val" "var" "typealias"
  "constructor" "init" "companion" "enum" "data" "sealed" "annotation" "inner"
  "value" "by" "where" "get" "set" "field" "delegate" "dynamic"
] @keyword

[
  "if" "else" "when" "for" "while" "do" "try" "catch" "finally" "throw"
  "return" "return@" "in" "!in" "is" "!is" "as" "as?"
] @keyword

[
  "public" "private" "protected" "internal" "open" "final" "abstract" "override"
  "lateinit" "const" "suspend" "inline" "noinline" "crossinline" "tailrec"
  "operator" "infix" "external" "vararg" "out" "expect" "actual"
] @keyword

["this" "this@" "super" "super@"] @variable.builtin

[
  "=" "+=" "-=" "*=" "/=" "%=" "==" "!=" "===" "!==" "<" ">" "<=" ">="
  "+" "-" "*" "/" "%" "++" "--" "!" "!!" "&&" "||" "?:" "?." ".." "..<" "->" "::"
] @operator

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ";" ":"] @punctuation.delimiter
