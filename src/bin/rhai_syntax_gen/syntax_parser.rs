fn select(frontier: &[Cursor], lookahead: &str) -> Option<usize> {
    // Select a Rhai parse operation, not a single grammar route. All routes
    // requesting that operation remain eligible on the next prefix replay.
    let mut fallback = None;
    for cursor in frontier {
        if let Instruction::Token { token, .. } = GRAPH[cursor.node] {
            match TOKENS[token] {
                "$block$" if lookahead == "{" => return Some(token),
                "$block$" if fallback.is_none() => fallback = Some(token),
                "$ident$" | "$expr$" => fallback = Some(token),
                literal if !marker(literal) && literal == lookahead => return Some(token),
                _ => {}
            }
        }
    }
    fallback
}

fn syntax_parser(
    engine: &mut Engine,
    keyword: &'static str,
    roots: &'static [usize],
) -> Result<
    impl Fn(&[ImmutableString], &str, &mut Dynamic) -> SyntaxParserResult,
    ParseError,
> {
    let tokens: Vec<_> = TOKENS
        .iter()
        .map(|&token| engine.get_interned_string(token))
        .collect();
    Ok(
        move |symbols: &[ImmutableString], lookahead: &str, state: &mut Dynamic| {
            // This deliberately trades persistent trace machinery for O(n^2)
            // prefix work. n counts custom-syntax segments, not expression
            // tokens. Unbounded grammars opt into this cost for long clauses.
            let frontier = matching(roots, symbols, false)?;
            if let Some(token) = select(&frontier, lookahead) {
                return Ok(Some(tokens[token].clone()));
            }
            // Only acceptance reconstructs captures. The final state contains
            // no frontier/counters; eval_syntax reads records, not the graph.
            *state = finish(matching(roots, symbols, true)?, keyword)?;
            Ok(None)
        },
    )
}
