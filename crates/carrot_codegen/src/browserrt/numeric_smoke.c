typedef __UINT64_TYPE__ U64;
typedef __UINT32_TYPE__ U32;
typedef unsigned __int128 U;
typedef __int128 I;
typedef union { U u; I i; struct{U64 lo,hi;} w; } Word;
struct Result { Word out; int checked; };
extern I __muloti4(I,I,int*);
__attribute__((export_name("arithmetic"))) void arithmetic(int op,U64 a0,U64 a1,U64 b0,U64 b1,int sh,struct Result *out) {
    Word a={.w={a0,a1}}, b={.w={b0,b1}};
    switch(op) {
    case 0: out->out.u=a.u<<sh; break;
    case 1: out->out.u=a.u>>sh; break;
    case 2: out->out.i=a.i>>sh; break;
    case 3: out->out.u=a.u*b.u; break;
    case 4: out->out.i=__muloti4(a.i,b.i,&out->checked); break;
    }
}
__attribute__((export_name("tofloat"))) double tofloat(int op,U64 lo,U64 hi){
    Word a={.w={lo,hi}};
    switch(op) {
    case 0: return (double)a.u;
    case 1: return (double)a.i;
    case 2: return (float)a.u;
    default: return (float)a.i;
    }
}
__attribute__((export_name("fromfloat"))) void fromfloat(int op,double number,Word *out){
    switch(op) {
    case 0: out->u=(U)number; break;
    case 1: out->i=(I)number; break;
    case 2: out->u=(U)(float)number; break;
    case 3: out->i=(I)(float)number; break;
    }
}
