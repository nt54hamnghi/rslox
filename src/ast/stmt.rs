use crate::ast::NodeId;
use crate::ast::expr::Expr;

#[derive(Debug, Clone)]
pub struct Stmt {
    id: NodeId,
    kind: StmtKind,
}

impl Stmt {
    fn new(kind: StmtKind) -> Self {
        Self {
            id: NodeId::next(),
            kind,
        }
    }

    pub fn new_print(expr: Expr) -> Self {
        Self::new(StmtKind::Print(expr))
    }

    pub fn new_expr(expr: Expr) -> Self {
        Self::new(StmtKind::Expr(expr))
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn kind(&self) -> &StmtKind {
        &self.kind
    }

    /// Returns the node ID and the expression to print.
    ///
    /// # Panics
    ///
    /// Panics if this statement is not [`StmtKind::Print`].
    pub fn expect_print(&self) -> (NodeId, &Expr) {
        let StmtKind::Print(expr) = &self.kind else {
            panic!();
        };
        (self.id, expr)
    }

    /// Returns the node ID and the expression to evaluate.
    ///
    /// # Panics
    ///
    /// Panics if this statement is not [`StmtKind::Expr`].
    pub fn expect_expr(&self) -> (NodeId, &Expr) {
        let StmtKind::Expr(expr) = &self.kind else {
            panic!();
        };
        (self.id, expr)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub enum StmtKind {
    Print(Expr),
    Expr(Expr),
}
