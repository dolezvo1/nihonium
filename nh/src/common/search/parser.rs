use crate::common::search::ast::Expr;
use lalrpop_util::lalrpop_mod;

lalrpop_mod!(search, "/common/search/search.rs");

pub fn parse(input: &str) -> Result<Expr, String> {
    search::ExprParser::new()
        .parse(input)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_case_sensitive_literal() {
        let e = parse(r#""foo""#).unwrap();
        assert_eq!(
            e,
            Expr::Literal {
                search_term: "foo".to_owned(),
                search_insensitively: false
            }
        )
    }

    #[test]
    fn test_case_insensitive_literal() {
        let e = parse(r#""bar"i"#).unwrap();
        assert_eq!(
            e,
            Expr::Literal {
                search_term: "bar".to_owned(),
                search_insensitively: true
            }
        )
    }

    #[test]
    fn test_and1() {
        let e = parse(r#""foo"i AND "bar""#).unwrap();
        assert_eq!(
            e,
            Expr::And(
                Box::new(Expr::Literal {
                    search_term: "foo".to_owned(),
                    search_insensitively: true
                }),
                Box::new(Expr::Literal {
                    search_term: "bar".to_owned(),
                    search_insensitively: false
                }),
            )
        )
    }

    #[test]
    fn test_and2() {
        let e = parse(r#"("foo" AND "bar")"#).unwrap();
        assert_eq!(
            e,
            Expr::And(
                Box::new(Expr::Literal {
                    search_term: "foo".to_owned(),
                    search_insensitively: false
                }),
                Box::new(Expr::Literal {
                    search_term: "bar".to_owned(),
                    search_insensitively: false
                }),
            )
        )
    }

    #[test]
    fn test_implicit_and() {
        let e = parse(r#"("foo" OR "bar") (NOT "baz")"#).unwrap();
        assert_eq!(
            e,
            Expr::And(
                Box::new(Expr::Or(
                    Box::new(Expr::Literal {
                        search_term: "foo".to_owned(),
                        search_insensitively: false
                    }),
                    Box::new(Expr::Literal {
                        search_term: "bar".to_owned(),
                        search_insensitively: false
                    }),
                )),
                Box::new(Expr::Not(Box::new(Expr::Literal {
                    search_term: "baz".to_owned(),
                    search_insensitively: false
                }),)),
            )
        )
    }
}
