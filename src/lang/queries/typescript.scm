; ROST-owned definition patterns for TypeScript and TSX only, run together with
; ecma.scm (tree-sitter-typescript 0.23).

(interface_declaration name: (type_identifier) @name) @definition.interface
(type_alias_declaration name: (type_identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.enum
(abstract_class_declaration name: (type_identifier) @name) @definition.class
(internal_module name: (_) @name) @definition.module
(module name: (_) @name) @definition.module
(function_signature name: (identifier) @name) @definition.function
(method_signature name: (_) @name) @definition.method
(abstract_method_signature name: (_) @name) @definition.method

; Class fields holding functions: `private save = async () => {}`.
(public_field_definition
  name: (_) @name
  value: [(arrow_function) (function_expression)]) @definition.method
