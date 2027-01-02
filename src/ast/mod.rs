//! Module defining the AST (abstract syntax tree).

#[allow(clippy::module_inception)]
pub mod ast;
pub mod expr;
pub mod flags;
pub mod pattern;
pub mod stmt;

pub use ast::{ASTNode, AST};
#[cfg(not(feature = "no_custom_syntax"))]
pub use expr::CustomExpr;
pub use expr::{BinaryExpr, Expr, FnCallExpr};
pub use flags::ASTFlags;
#[cfg(not(feature = "no_index"))]
pub use pattern::ArrayRest;
#[cfg(not(feature = "no_object"))]
pub use pattern::MapProperty;
#[cfg(any(not(feature = "no_index"), not(feature = "no_object")))]
pub use pattern::Pattern;
pub use stmt::{
    CaseBlocksList, FlowControl, OpAssignment, Stmt, StmtBlock, StmtBlockContainer,
    SwitchCasesCollection,
};
