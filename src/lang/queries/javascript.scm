; ROST-owned definition patterns for JavaScript and JSX only, run together with
; ecma.scm (tree-sitter-javascript 0.25).

; Class fields holding functions: `handleClick = () => {}`.
(field_definition
  property: (_) @name
  value: [(arrow_function) (function_expression)]) @definition.method
