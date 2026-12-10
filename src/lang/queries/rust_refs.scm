; ROST-owned reference patterns for Rust. References are name-based (FR-SY-2).
; A reference capture without `@name` (imports) stands for every identifier in it.

(call_expression function: (identifier) @name) @reference.call
(call_expression function: (field_expression field: (field_identifier) @name)) @reference.call
(call_expression function: (scoped_identifier name: (identifier) @name)) @reference.call
(call_expression function: (generic_function function: (identifier) @name)) @reference.call
(call_expression
  function: (generic_function function: (scoped_identifier name: (identifier) @name))) @reference.call
(call_expression
  function: (generic_function function: (field_expression field: (field_identifier) @name))) @reference.call
(macro_invocation macro: (identifier) @name) @reference.call
(macro_invocation macro: (scoped_identifier name: (identifier) @name)) @reference.call

; Macro arguments are not parsed as expressions: tree-sitter keeps them as a
; flat token tree. A word directly followed by a `(...)` group is a call
; (`save(x)`, `s.save(x)`, `a::save(x)`); a word directly followed by `!` and a
; group is a nested macro; a word directly followed by `::` is a path segment.
; `items[0]` and `{ x }` groups are not calls.
(token_tree (identifier) @name . (token_tree . "(")) @reference.call
(token_tree (identifier) @name . "!" . (token_tree)) @reference.call
(token_tree (identifier) @name . "::") @reference.type

(scoped_identifier path: (identifier) @name) @reference.type
(type_identifier) @name @reference.type

(use_declaration argument: (_) @reference.import)
