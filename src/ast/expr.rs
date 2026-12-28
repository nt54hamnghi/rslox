use std::rc::Rc;

use crate::alloc::string::Str;
use crate::ast::NodeId;
use crate::value::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    // Integer arithmetic operators
    Add,
    Sub,
    Mul,
    Div,
    Neg,

    // Integer comparison operators
    Eq, // ==
    Ne, // !=
    Gt, // >
    Ge, // >=
    Lt, // <
    Le, // <=

    // Boolean operators
    Not,
    And,
    Or,

    // Assignment
    Assign,
}

#[derive(Debug, Clone)]
pub struct Expr {
    id: NodeId,
    kind: ExprKind,
}

// Compare only the expression tree.
#[cfg(test)]
impl PartialEq for Expr {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}

impl Expr {
    fn new(kind: ExprKind) -> Self {
        Self {
            id: NodeId::next(),
            kind,
        }
    }

    pub fn new_literal(value: Value) -> Self {
        Self::new(ExprKind::Literal(value))
    }

    pub fn new_var(name: Str) -> Self {
        Self::new(ExprKind::Var(name))
    }

    pub fn new_assign(name: Str, value: Expr) -> Self {
        Self::new(ExprKind::Assign(AssignExpr {
            name,
            value: Rc::new(value),
        }))
    }

    pub fn new_grouping(expr: Expr) -> Self {
        Self::new(ExprKind::Grouping(GroupingExpr {
            expr: Rc::new(expr),
        }))
    }

    pub fn new_unary(op: Op, expr: Expr) -> Self {
        Self::new(ExprKind::Unary(UnaryExpr {
            op,
            operand: Rc::new(expr),
        }))
    }

    pub fn new_binary(op: Op, lhs: Expr, rhs: Expr) -> Self {
        Self::new(ExprKind::Binary(BinaryExpr {
            left: Rc::new(lhs),
            op,
            right: Rc::new(rhs),
        }))
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn kind(&self) -> &ExprKind {
        &self.kind
    }

    /// Returns the node ID and a reference to the literal value.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Literal`].
    pub fn expect_literal(&self) -> (NodeId, &Value) {
        let ExprKind::Literal(value) = &self.kind else {
            panic!();
        };
        (self.id, value)
    }

    /// Returns the node ID and the variable name.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Var`].
    pub fn expect_var(&self) -> (NodeId, Str) {
        let ExprKind::Var(name) = &self.kind else {
            panic!();
        };
        (self.id, *name)
    }

    /// Returns the node ID and a reference to the assignment expression.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Assign`].
    pub fn expect_assign(&self) -> (NodeId, &AssignExpr) {
        let ExprKind::Assign(expr) = &self.kind else {
            panic!();
        };
        (self.id, expr)
    }

    /// Returns the node ID and a reference to the grouping expression.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Grouping`].
    pub fn expect_grouping(&self) -> (NodeId, &GroupingExpr) {
        let ExprKind::Grouping(expr) = &self.kind else {
            panic!();
        };
        (self.id, expr)
    }

    /// Returns the node ID and a reference to the unary expression.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Unary`].
    pub fn expect_unary(&self) -> (NodeId, &UnaryExpr) {
        let ExprKind::Unary(expr) = &self.kind else {
            panic!();
        };
        (self.id, expr)
    }

    /// Returns the node ID and a reference to the binary expression.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Binary`].
    pub fn expect_binary(&self) -> (NodeId, &BinaryExpr) {
        let ExprKind::Binary(expr) = &self.kind else {
            panic!();
        };
        (self.id, expr)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub enum ExprKind {
    Literal(Value),
    Var(Str),
    Assign(AssignExpr),
    Grouping(GroupingExpr),
    Unary(UnaryExpr),
    Binary(BinaryExpr),
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct AssignExpr {
    pub name: Str,
    pub value: Rc<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct GroupingExpr {
    pub expr: Rc<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct UnaryExpr {
    pub op: Op,
    pub operand: Rc<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct BinaryExpr {
    pub left: Rc<Expr>,
    pub op: Op,
    pub right: Rc<Expr>,
}

impl From<Value> for Expr {
    fn from(value: Value) -> Self {
        Self::new_literal(value)
    }
}
