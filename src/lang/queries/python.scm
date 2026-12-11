; ROST-owned definition patterns for Python (tree-sitter-python 0.25).
; A function directly inside a class becomes a method (see `resolve`).

; A decorated definition starts at its first decorator. These patterns come
; first: of two definitions on one name, the earlier pattern wins.
(decorated_definition
  definition: (class_definition name: (identifier) @name)) @definition.class
(decorated_definition
  definition: (function_definition name: (identifier) @name)) @definition.function

(class_definition name: (identifier) @name) @definition.class
(function_definition name: (identifier) @name) @definition.function

; Module-level UPPER_CASE names are constants by convention.
(module
  (expression_statement
    (assignment left: (identifier) @name)) @definition.constant
  (#match? @name "^[A-Z][A-Z0-9_]*$"))

; Type aliases: `Vector = list[float]` is not distinguishable from an
; assignment, but `type Vector = list[float]` (3.12) is.
(type_alias_statement left: (type (identifier) @name)) @definition.type
