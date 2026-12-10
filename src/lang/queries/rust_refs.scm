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

(scoped_identifier path: (identifier) @name) @reference.type
(type_identifier) @name @reference.type

(use_declaration argument: (_) @reference.import)
