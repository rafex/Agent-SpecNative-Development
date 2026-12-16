/// Orden explícita `/template [nombre]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateCommand {
    pub name: Option<String>,
}

/// Interpreta sólo un `/template` aislado; cualquier otro texto no es una orden.
pub fn parse_template_command(text: &str) -> Option<TemplateCommand> {
    let mut words = text.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case("/template") {
        return None;
    }
    let name = words.next();
    if words.next().is_some() {
        return None;
    }
    match name {
        None => Some(TemplateCommand { name: None }),
        Some(name) if is_slug(name) => Some(TemplateCommand {
            name: Some(name.to_string()),
        }),
        Some(_) => None,
    }
}

fn is_slug(value: &str) -> bool {
    let mut chars = value.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_template_command_is_parsed() {
        assert_eq!(
            parse_template_command("/template feature-rest-endpoint"),
            Some(TemplateCommand {
                name: Some("feature-rest-endpoint".into())
            })
        );
        assert_eq!(
            parse_template_command("  /template  "),
            Some(TemplateCommand { name: None })
        );
        assert_eq!(
            parse_template_command("usa una plantilla feature-rest-endpoint"),
            None
        );
        assert_eq!(
            parse_template_command("idea: /template feature-rest-endpoint"),
            None
        );
    }
}
