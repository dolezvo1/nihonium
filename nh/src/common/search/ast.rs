#[derive(Debug, PartialEq)]
pub enum Expr {
    Literal {
        search_term: String,
        search_insensitively: bool,
    },
    Not(Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
}
