; ROST-owned definition patterns shared by JavaScript, TypeScript and TSX.
; Only node types present in all three grammars may appear here.
; When two patterns capture the same name, the earlier pattern wins, so the
; function patterns must stay before the constant patterns.

(function_declaration name: (identifier) @name) @definition.function
(generator_function_declaration name: (identifier) @name) @definition.function
(class_declaration name: (_) @name) @definition.class
(method_definition name: (_) @name) @definition.method

(lexical_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression) (generator_function)])) @definition.function
(variable_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression) (generator_function)])) @definition.function

(program
  (lexical_declaration "const" (variable_declarator name: (identifier) @name)) @definition.constant)
(program
  (export_statement
    declaration: (lexical_declaration "const" (variable_declarator name: (identifier) @name)) @definition.constant))
