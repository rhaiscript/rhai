/// Incremental state for `$raw$` parsing, whose callback must not be replayed.
#[derive(Clone)]
struct RawProgress {
    /// Reachable graph positions after the most recently consumed segment.
    frontier: Vec<Cursor>,
    /// Active raw token and its accumulated text, if character mode is active.
    active: Option<(usize, String)>,
}

fn advance(
    frontier: Vec<Cursor>,
    token: usize,
    raw: Option<&str>,
) -> Result<Vec<Cursor>, ParseError> {
    let mut pending = Vec::new();
    for mut cursor in frontier {
        if let Instruction::Token {
            token: expected,
            next,
        } = GRAPH[cursor.node]
        {
            if expected == token {
                cursor.matched.consume(token, raw)?;
                cursor.node = next;
                pending.push(cursor);
            }
        }
    }
    close(pending)
}

fn syntax_raw_parser(
    engine: &mut Engine,
    keyword: &'static str,
    roots: &'static [usize],
    raw: impl Fn(&mut String, char) -> bool,
) -> Result<
    impl Fn(&[ImmutableString], &mut Dynamic) -> SyntaxParserResult,
    ParseError,
> {
    let tokens: Vec<_> = TOKENS
        .iter()
        .map(|&token| engine.get_interned_string(token))
        .collect();
    Ok(move |symbols: &[ImmutableString], state: &mut Dynamic| {
        if state.is_unit() {
            *state = Dynamic::from(RawProgress {
                frontier: matching(roots, symbols, true)?,
                active: None,
            });
        }
        let mut progress = state
            .write_lock::<RawProgress>()
            .ok_or_else(|| syntax_error(keyword, "invalid raw parser state"))?;
        if let Some((token, mut text)) = progress.active.take() {
            let mut chars = symbols
                .last()
                .ok_or_else(|| syntax_error(keyword, "missing raw character"))?
                .chars();
            let ch = chars.next().ok_or_else(|| {
                syntax_error(
                    keyword,
                    format!("unterminated raw text in `{keyword}` syntax"),
                )
            })?;
            if chars.next().is_some() {
                return Err(syntax_error(keyword, "invalid raw character"));
            }
            if raw(&mut text, ch) {
                progress.active = Some((token, text));
                return Ok(Some(tokens[token].clone()));
            }
            // The terminating character was consumed by Rhai. The callback
            // decides whether it belongs in text; never replay it or the
            // preceding characters when returning to token-mode parsing.
            progress.frontier =
                advance(core::mem::take(&mut progress.frontier), token, Some(&text))?;
        }
        if let Some(token) = progress
            .frontier
            .iter()
            .find_map(|cursor| match GRAPH[cursor.node] {
                Instruction::Token { token, .. } => Some(token),
                _ => None,
            })
        {
            if TOKENS[token] == "$raw$" {
                progress.active = Some((token, String::new()));
            } else {
                // Advance before asking Rhai to consume the literal/marker.
                // The next callback occurs only after successful consumption;
                // on failure Rhai discards this unfinished syntax entirely.
                progress.frontier = advance(core::mem::take(&mut progress.frontier), token, None)?;
            }
            return Ok(Some(tokens[token].clone()));
        }
        let finalized = finish(core::mem::take(&mut progress.frontier), keyword)?;
        drop(progress);
        *state = finalized;
        Ok(None)
    })
}
