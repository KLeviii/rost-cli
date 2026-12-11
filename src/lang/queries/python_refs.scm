; ROST-owned reference patterns for Python. References are name-based (FR-SY-2).

(call function: (identifier) @name) @reference.call
(call function: (attribute attribute: (identifier) @name)) @reference.call
(decorator (identifier) @name) @reference.call
(decorator (attribute attribute: (identifier) @name)) @reference.call

(class_definition superclasses: (argument_list (identifier) @name)) @reference.type
(class_definition
  superclasses: (argument_list (attribute attribute: (identifier) @name))) @reference.type
(type (identifier) @name) @reference.type
(type (generic_type (identifier) @name)) @reference.type
(type (attribute attribute: (identifier) @name)) @reference.type

; `from a.b import c, d as e`: the imported names, not the module path.
(import_from_statement name: (dotted_name (identifier) @name)) @reference.import
(import_from_statement
  name: (aliased_import name: (dotted_name (identifier) @name))) @reference.import
(import_statement name: (dotted_name (identifier) @name)) @reference.import
(import_statement
  name: (aliased_import name: (dotted_name (identifier) @name))) @reference.import
