# ADR 0024 — Keep Explicit Braces Instead of Indentation-Based Blocks

## Status
Accepted (Wave 22).

## Context
Wave 20–22 evaluated adding optional Python-style colon-indented blocks
(`fn add(a, b: i64) -> i64:\n    return a + b` or `if cond:\n    ...`) as a
lexer-level `INDENT`/`DEDENT` desugaring into `{` / `}`.

## Conflicts Identified
1. **Ambiguous `:`**: In UMAY, `:` already appears in type annotations (`x: i64`),
   struct literal fields (`Point { x: 1 }`), struct patterns, trait supertrait
   lists (`trait Sub: Base`), and path qualifiers (`::`). Distinguishing a block
   colon from a trailing type annotation across newline continuations is fragile
   when combined with optional semicolons (ADR 0004).
2. **Error recovery & fuzzing**: Synthesizing `DEDENT` tokens inside malformed or
   truncated inputs degrades parser recovery and produces cascading brace-mismatch
   diagnostics instead of pinpoint errors.
3. **One canonical form**: Shipping both `{}` blocks and `:`-indented blocks
   doubles the surface syntax LLM agents must choose between, hurting first-pass
   generation consistency.

## Decision
Keep `{ ... }` as the single canonical block delimiter. Deliver Python-like
readability and low token overhead through unambiguous expression/pattern
ergonomics instead:

- Optional semicolons (ADR 0004)
- Expression-bodied functions (`fn double(x: i64) -> i64 = x * 2`)
- Grouped parameter types (`fn add(a, b: i64) -> i64 = a + b`)
- Pipeline operator (`|>`)
- Bare `Some`/`None`/`Ok`/`Err` in expressions and patterns
- Chained comparisons (`0 <= i < len`)
- Null-coalescing (`opt ?? default`)
- Range membership (`x in 0..len`, `x in 0..=max`)
- Triple-quoted multiline strings (`"""..."""`, `r"""..."""`)
- `let ... else`, `if let`, `while let`

## Consequences
- Zero lexer `INDENT`/`DEDENT` complexity; zero risk to existing `{}` code.
- Parser recovery and prefix-truncation fuzz guarantees remain intact.
- AI agents generate one consistent block form with significantly fewer tokens
  in expressions, patterns, and control flow.
