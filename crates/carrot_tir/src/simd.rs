//! Portable vector operations. Values cross the intrinsic boundary as scalar-aligned arrays.

use crate::{IntTy, Ty};

/// A checked SIMD intrinsic, shared by type checking, interpretation, and LLVM lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimdOp {
    Validate,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Neg,
    And,
    Or,
    Xor,
    Not,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Select,
    Sum,
    Product,
    MinReduce,
    MaxReduce,
    AndReduce,
    OrReduce,
    XorReduce,
    Min,
    Max,
    Abs,
    SaturatingAdd,
    SaturatingSub,
    Sqrt,
    MulAdd,
    Floor,
    Ceil,
    Round,
    Trunc,
    Reverse,
    Cast,
}

impl SimdOp {
    /// Resolves the compiler-private intrinsic spelling.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name.strip_prefix("__simd_")? {
            "validate" => Self::Validate,
            "add" => Self::Add,
            "sub" => Self::Sub,
            "mul" => Self::Mul,
            "div" => Self::Div,
            "rem" => Self::Rem,
            "neg" => Self::Neg,
            "and" => Self::And,
            "or" => Self::Or,
            "xor" => Self::Xor,
            "not" => Self::Not,
            "shl" => Self::Shl,
            "shr" => Self::Shr,
            "eq" => Self::Eq,
            "ne" => Self::Ne,
            "lt" => Self::Lt,
            "le" => Self::Le,
            "gt" => Self::Gt,
            "ge" => Self::Ge,
            "select" => Self::Select,
            "sum" => Self::Sum,
            "product" => Self::Product,
            "min_reduce" => Self::MinReduce,
            "max_reduce" => Self::MaxReduce,
            "and_reduce" => Self::AndReduce,
            "or_reduce" => Self::OrReduce,
            "xor_reduce" => Self::XorReduce,
            "min" => Self::Min,
            "max" => Self::Max,
            "abs" => Self::Abs,
            "saturating_add" => Self::SaturatingAdd,
            "saturating_sub" => Self::SaturatingSub,
            "sqrt" => Self::Sqrt,
            "mul_add" => Self::MulAdd,
            "floor" => Self::Floor,
            "ceil" => Self::Ceil,
            "round" => Self::Round,
            "trunc" => Self::Trunc,
            "reverse" => Self::Reverse,
            "cast" => Self::Cast,
            _ => return None,
        })
    }

    pub fn arity(self) -> usize {
        use SimdOp::*;
        match self {
            Select | MulAdd => 3,
            Add | Sub | Mul | Div | Rem | And | Or | Xor | Shl | Shr | Eq | Ne | Lt | Le | Gt | Ge | Min | Max
            | SaturatingAdd | SaturatingSub => 2,
            _ => 1,
        }
    }

    pub fn comparison(self) -> bool {
        matches!(self, Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge)
    }

    pub fn reduction(self) -> bool {
        matches!(
            self,
            Self::Sum
                | Self::Product
                | Self::MinReduce
                | Self::MaxReduce
                | Self::AndReduce
                | Self::OrReduce
                | Self::XorReduce
        )
    }

    pub fn accepts(self, elem: &Ty) -> bool {
        use SimdOp::*;
        if matches!(elem, Ty::Param(_) | Ty::Error) {
            return true;
        }
        let int = matches!(
            elem,
            Ty::Int(
                IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64 | IntTy::U8 | IntTy::U16 | IntTy::U32 | IntTy::U64
            )
        );
        let float = matches!(elem, Ty::Float(_));
        match self {
            Rem | Shl | Shr | AndReduce | OrReduce | XorReduce | SaturatingAdd | SaturatingSub => int,
            And | Or | Xor | Not => int || *elem == Ty::Bool,
            Sqrt | MulAdd | Floor | Ceil | Round | Trunc => float,
            Reverse => int || float || *elem == Ty::Bool,
            _ => int || float,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intrinsic_domains_exclude_unsupported_elements() {
        assert!(SimdOp::Add.accepts(&Ty::Int(IntTy::U64)));
        assert!(!SimdOp::Add.accepts(&Ty::Int(IntTy::I128)));
        assert!(!SimdOp::Add.accepts(&Ty::Bool));
        assert!(SimdOp::Not.accepts(&Ty::Bool));
        assert!(!SimdOp::Sqrt.accepts(&Ty::Int(IntTy::I32)));
        assert_eq!(SimdOp::named("__simd_mul_add"), Some(SimdOp::MulAdd));
        assert_eq!(SimdOp::named("__simd_unknown"), None);
    }
}
