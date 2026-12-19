#include <stdint.h>
#include <stddef.h>
#include <stdarg.h>
#ifdef _WIN32
#include <windows.h>
#define EXPORT __declspec(dllexport)
#else
#include <pthread.h>
#define EXPORT __attribute__((visibility("default")))
#endif
struct Bytes1 { uint8_t data[1]; };
EXPORT struct Bytes1 round_1(struct Bytes1 v) { v.data[0] += 1; v.data[0] += 2; return v; }
EXPORT struct Bytes1 apply_1(struct Bytes1 (*cb)(struct Bytes1), struct Bytes1 v) { return round_1(cb(v)); }
EXPORT uint64_t size_1(void) { return sizeof(struct Bytes1) * 256 + _Alignof(struct Bytes1); }
struct Bytes2 { uint8_t data[2]; };
EXPORT struct Bytes2 round_2(struct Bytes2 v) { v.data[0] += 1; v.data[1] += 2; return v; }
EXPORT struct Bytes2 apply_2(struct Bytes2 (*cb)(struct Bytes2), struct Bytes2 v) { return round_2(cb(v)); }
EXPORT uint64_t size_2(void) { return sizeof(struct Bytes2) * 256 + _Alignof(struct Bytes2); }
struct Bytes3 { uint8_t data[3]; };
EXPORT struct Bytes3 round_3(struct Bytes3 v) { v.data[0] += 1; v.data[2] += 2; return v; }
EXPORT struct Bytes3 apply_3(struct Bytes3 (*cb)(struct Bytes3), struct Bytes3 v) { return round_3(cb(v)); }
EXPORT uint64_t size_3(void) { return sizeof(struct Bytes3) * 256 + _Alignof(struct Bytes3); }
struct Bytes4 { uint8_t data[4]; };
EXPORT struct Bytes4 round_4(struct Bytes4 v) { v.data[0] += 1; v.data[3] += 2; return v; }
EXPORT struct Bytes4 apply_4(struct Bytes4 (*cb)(struct Bytes4), struct Bytes4 v) { return round_4(cb(v)); }
EXPORT uint64_t size_4(void) { return sizeof(struct Bytes4) * 256 + _Alignof(struct Bytes4); }
struct Bytes5 { uint8_t data[5]; };
EXPORT struct Bytes5 round_5(struct Bytes5 v) { v.data[0] += 1; v.data[4] += 2; return v; }
EXPORT struct Bytes5 apply_5(struct Bytes5 (*cb)(struct Bytes5), struct Bytes5 v) { return round_5(cb(v)); }
EXPORT uint64_t size_5(void) { return sizeof(struct Bytes5) * 256 + _Alignof(struct Bytes5); }
struct Bytes6 { uint8_t data[6]; };
EXPORT struct Bytes6 round_6(struct Bytes6 v) { v.data[0] += 1; v.data[5] += 2; return v; }
EXPORT struct Bytes6 apply_6(struct Bytes6 (*cb)(struct Bytes6), struct Bytes6 v) { return round_6(cb(v)); }
EXPORT uint64_t size_6(void) { return sizeof(struct Bytes6) * 256 + _Alignof(struct Bytes6); }
struct Bytes7 { uint8_t data[7]; };
EXPORT struct Bytes7 round_7(struct Bytes7 v) { v.data[0] += 1; v.data[6] += 2; return v; }
EXPORT struct Bytes7 apply_7(struct Bytes7 (*cb)(struct Bytes7), struct Bytes7 v) { return round_7(cb(v)); }
EXPORT uint64_t size_7(void) { return sizeof(struct Bytes7) * 256 + _Alignof(struct Bytes7); }
struct Bytes8 { uint8_t data[8]; };
EXPORT struct Bytes8 round_8(struct Bytes8 v) { v.data[0] += 1; v.data[7] += 2; return v; }
EXPORT struct Bytes8 apply_8(struct Bytes8 (*cb)(struct Bytes8), struct Bytes8 v) { return round_8(cb(v)); }
EXPORT uint64_t size_8(void) { return sizeof(struct Bytes8) * 256 + _Alignof(struct Bytes8); }
struct Bytes9 { uint8_t data[9]; };
EXPORT struct Bytes9 round_9(struct Bytes9 v) { v.data[0] += 1; v.data[8] += 2; return v; }
EXPORT struct Bytes9 apply_9(struct Bytes9 (*cb)(struct Bytes9), struct Bytes9 v) { return round_9(cb(v)); }
EXPORT uint64_t size_9(void) { return sizeof(struct Bytes9) * 256 + _Alignof(struct Bytes9); }
struct Bytes10 { uint8_t data[10]; };
EXPORT struct Bytes10 round_10(struct Bytes10 v) { v.data[0] += 1; v.data[9] += 2; return v; }
EXPORT struct Bytes10 apply_10(struct Bytes10 (*cb)(struct Bytes10), struct Bytes10 v) { return round_10(cb(v)); }
EXPORT uint64_t size_10(void) { return sizeof(struct Bytes10) * 256 + _Alignof(struct Bytes10); }
struct Bytes11 { uint8_t data[11]; };
EXPORT struct Bytes11 round_11(struct Bytes11 v) { v.data[0] += 1; v.data[10] += 2; return v; }
EXPORT struct Bytes11 apply_11(struct Bytes11 (*cb)(struct Bytes11), struct Bytes11 v) { return round_11(cb(v)); }
EXPORT uint64_t size_11(void) { return sizeof(struct Bytes11) * 256 + _Alignof(struct Bytes11); }
struct Bytes12 { uint8_t data[12]; };
EXPORT struct Bytes12 round_12(struct Bytes12 v) { v.data[0] += 1; v.data[11] += 2; return v; }
EXPORT struct Bytes12 apply_12(struct Bytes12 (*cb)(struct Bytes12), struct Bytes12 v) { return round_12(cb(v)); }
EXPORT uint64_t size_12(void) { return sizeof(struct Bytes12) * 256 + _Alignof(struct Bytes12); }
struct Bytes13 { uint8_t data[13]; };
EXPORT struct Bytes13 round_13(struct Bytes13 v) { v.data[0] += 1; v.data[12] += 2; return v; }
EXPORT struct Bytes13 apply_13(struct Bytes13 (*cb)(struct Bytes13), struct Bytes13 v) { return round_13(cb(v)); }
EXPORT uint64_t size_13(void) { return sizeof(struct Bytes13) * 256 + _Alignof(struct Bytes13); }
struct Bytes14 { uint8_t data[14]; };
EXPORT struct Bytes14 round_14(struct Bytes14 v) { v.data[0] += 1; v.data[13] += 2; return v; }
EXPORT struct Bytes14 apply_14(struct Bytes14 (*cb)(struct Bytes14), struct Bytes14 v) { return round_14(cb(v)); }
EXPORT uint64_t size_14(void) { return sizeof(struct Bytes14) * 256 + _Alignof(struct Bytes14); }
struct Bytes15 { uint8_t data[15]; };
EXPORT struct Bytes15 round_15(struct Bytes15 v) { v.data[0] += 1; v.data[14] += 2; return v; }
EXPORT struct Bytes15 apply_15(struct Bytes15 (*cb)(struct Bytes15), struct Bytes15 v) { return round_15(cb(v)); }
EXPORT uint64_t size_15(void) { return sizeof(struct Bytes15) * 256 + _Alignof(struct Bytes15); }
struct Bytes16 { uint8_t data[16]; };
EXPORT struct Bytes16 round_16(struct Bytes16 v) { v.data[0] += 1; v.data[15] += 2; return v; }
EXPORT struct Bytes16 apply_16(struct Bytes16 (*cb)(struct Bytes16), struct Bytes16 v) { return round_16(cb(v)); }
EXPORT uint64_t size_16(void) { return sizeof(struct Bytes16) * 256 + _Alignof(struct Bytes16); }
struct Bytes17 { uint8_t data[17]; };
EXPORT struct Bytes17 round_17(struct Bytes17 v) { v.data[0] += 1; v.data[16] += 2; return v; }
EXPORT struct Bytes17 apply_17(struct Bytes17 (*cb)(struct Bytes17), struct Bytes17 v) { return round_17(cb(v)); }
EXPORT uint64_t size_17(void) { return sizeof(struct Bytes17) * 256 + _Alignof(struct Bytes17); }
struct Bytes18 { uint8_t data[18]; };
EXPORT struct Bytes18 round_18(struct Bytes18 v) { v.data[0] += 1; v.data[17] += 2; return v; }
EXPORT struct Bytes18 apply_18(struct Bytes18 (*cb)(struct Bytes18), struct Bytes18 v) { return round_18(cb(v)); }
EXPORT uint64_t size_18(void) { return sizeof(struct Bytes18) * 256 + _Alignof(struct Bytes18); }
struct Bytes19 { uint8_t data[19]; };
EXPORT struct Bytes19 round_19(struct Bytes19 v) { v.data[0] += 1; v.data[18] += 2; return v; }
EXPORT struct Bytes19 apply_19(struct Bytes19 (*cb)(struct Bytes19), struct Bytes19 v) { return round_19(cb(v)); }
EXPORT uint64_t size_19(void) { return sizeof(struct Bytes19) * 256 + _Alignof(struct Bytes19); }
struct Bytes20 { uint8_t data[20]; };
EXPORT struct Bytes20 round_20(struct Bytes20 v) { v.data[0] += 1; v.data[19] += 2; return v; }
EXPORT struct Bytes20 apply_20(struct Bytes20 (*cb)(struct Bytes20), struct Bytes20 v) { return round_20(cb(v)); }
EXPORT uint64_t size_20(void) { return sizeof(struct Bytes20) * 256 + _Alignof(struct Bytes20); }
struct Bytes21 { uint8_t data[21]; };
EXPORT struct Bytes21 round_21(struct Bytes21 v) { v.data[0] += 1; v.data[20] += 2; return v; }
EXPORT struct Bytes21 apply_21(struct Bytes21 (*cb)(struct Bytes21), struct Bytes21 v) { return round_21(cb(v)); }
EXPORT uint64_t size_21(void) { return sizeof(struct Bytes21) * 256 + _Alignof(struct Bytes21); }
struct Bytes22 { uint8_t data[22]; };
EXPORT struct Bytes22 round_22(struct Bytes22 v) { v.data[0] += 1; v.data[21] += 2; return v; }
EXPORT struct Bytes22 apply_22(struct Bytes22 (*cb)(struct Bytes22), struct Bytes22 v) { return round_22(cb(v)); }
EXPORT uint64_t size_22(void) { return sizeof(struct Bytes22) * 256 + _Alignof(struct Bytes22); }
struct Bytes23 { uint8_t data[23]; };
EXPORT struct Bytes23 round_23(struct Bytes23 v) { v.data[0] += 1; v.data[22] += 2; return v; }
EXPORT struct Bytes23 apply_23(struct Bytes23 (*cb)(struct Bytes23), struct Bytes23 v) { return round_23(cb(v)); }
EXPORT uint64_t size_23(void) { return sizeof(struct Bytes23) * 256 + _Alignof(struct Bytes23); }
struct Bytes24 { uint8_t data[24]; };
EXPORT struct Bytes24 round_24(struct Bytes24 v) { v.data[0] += 1; v.data[23] += 2; return v; }
EXPORT struct Bytes24 apply_24(struct Bytes24 (*cb)(struct Bytes24), struct Bytes24 v) { return round_24(cb(v)); }
EXPORT uint64_t size_24(void) { return sizeof(struct Bytes24) * 256 + _Alignof(struct Bytes24); }
struct Bytes25 { uint8_t data[25]; };
EXPORT struct Bytes25 round_25(struct Bytes25 v) { v.data[0] += 1; v.data[24] += 2; return v; }
EXPORT struct Bytes25 apply_25(struct Bytes25 (*cb)(struct Bytes25), struct Bytes25 v) { return round_25(cb(v)); }
EXPORT uint64_t size_25(void) { return sizeof(struct Bytes25) * 256 + _Alignof(struct Bytes25); }
struct Bytes26 { uint8_t data[26]; };
EXPORT struct Bytes26 round_26(struct Bytes26 v) { v.data[0] += 1; v.data[25] += 2; return v; }
EXPORT struct Bytes26 apply_26(struct Bytes26 (*cb)(struct Bytes26), struct Bytes26 v) { return round_26(cb(v)); }
EXPORT uint64_t size_26(void) { return sizeof(struct Bytes26) * 256 + _Alignof(struct Bytes26); }
struct Bytes27 { uint8_t data[27]; };
EXPORT struct Bytes27 round_27(struct Bytes27 v) { v.data[0] += 1; v.data[26] += 2; return v; }
EXPORT struct Bytes27 apply_27(struct Bytes27 (*cb)(struct Bytes27), struct Bytes27 v) { return round_27(cb(v)); }
EXPORT uint64_t size_27(void) { return sizeof(struct Bytes27) * 256 + _Alignof(struct Bytes27); }
struct Bytes28 { uint8_t data[28]; };
EXPORT struct Bytes28 round_28(struct Bytes28 v) { v.data[0] += 1; v.data[27] += 2; return v; }
EXPORT struct Bytes28 apply_28(struct Bytes28 (*cb)(struct Bytes28), struct Bytes28 v) { return round_28(cb(v)); }
EXPORT uint64_t size_28(void) { return sizeof(struct Bytes28) * 256 + _Alignof(struct Bytes28); }
struct Bytes29 { uint8_t data[29]; };
EXPORT struct Bytes29 round_29(struct Bytes29 v) { v.data[0] += 1; v.data[28] += 2; return v; }
EXPORT struct Bytes29 apply_29(struct Bytes29 (*cb)(struct Bytes29), struct Bytes29 v) { return round_29(cb(v)); }
EXPORT uint64_t size_29(void) { return sizeof(struct Bytes29) * 256 + _Alignof(struct Bytes29); }
struct Bytes30 { uint8_t data[30]; };
EXPORT struct Bytes30 round_30(struct Bytes30 v) { v.data[0] += 1; v.data[29] += 2; return v; }
EXPORT struct Bytes30 apply_30(struct Bytes30 (*cb)(struct Bytes30), struct Bytes30 v) { return round_30(cb(v)); }
EXPORT uint64_t size_30(void) { return sizeof(struct Bytes30) * 256 + _Alignof(struct Bytes30); }
struct Bytes31 { uint8_t data[31]; };
EXPORT struct Bytes31 round_31(struct Bytes31 v) { v.data[0] += 1; v.data[30] += 2; return v; }
EXPORT struct Bytes31 apply_31(struct Bytes31 (*cb)(struct Bytes31), struct Bytes31 v) { return round_31(cb(v)); }
EXPORT uint64_t size_31(void) { return sizeof(struct Bytes31) * 256 + _Alignof(struct Bytes31); }
struct Bytes32 { uint8_t data[32]; };
EXPORT struct Bytes32 round_32(struct Bytes32 v) { v.data[0] += 1; v.data[31] += 2; return v; }
EXPORT struct Bytes32 apply_32(struct Bytes32 (*cb)(struct Bytes32), struct Bytes32 v) { return round_32(cb(v)); }
EXPORT uint64_t size_32(void) { return sizeof(struct Bytes32) * 256 + _Alignof(struct Bytes32); }
struct Bytes33 { uint8_t data[33]; };
EXPORT struct Bytes33 round_33(struct Bytes33 v) { v.data[0] += 1; v.data[32] += 2; return v; }
EXPORT struct Bytes33 apply_33(struct Bytes33 (*cb)(struct Bytes33), struct Bytes33 v) { return round_33(cb(v)); }
EXPORT uint64_t size_33(void) { return sizeof(struct Bytes33) * 256 + _Alignof(struct Bytes33); }
struct Bytes34 { uint8_t data[34]; };
EXPORT struct Bytes34 round_34(struct Bytes34 v) { v.data[0] += 1; v.data[33] += 2; return v; }
EXPORT struct Bytes34 apply_34(struct Bytes34 (*cb)(struct Bytes34), struct Bytes34 v) { return round_34(cb(v)); }
EXPORT uint64_t size_34(void) { return sizeof(struct Bytes34) * 256 + _Alignof(struct Bytes34); }
struct Bytes35 { uint8_t data[35]; };
EXPORT struct Bytes35 round_35(struct Bytes35 v) { v.data[0] += 1; v.data[34] += 2; return v; }
EXPORT struct Bytes35 apply_35(struct Bytes35 (*cb)(struct Bytes35), struct Bytes35 v) { return round_35(cb(v)); }
EXPORT uint64_t size_35(void) { return sizeof(struct Bytes35) * 256 + _Alignof(struct Bytes35); }
struct Bytes36 { uint8_t data[36]; };
EXPORT struct Bytes36 round_36(struct Bytes36 v) { v.data[0] += 1; v.data[35] += 2; return v; }
EXPORT struct Bytes36 apply_36(struct Bytes36 (*cb)(struct Bytes36), struct Bytes36 v) { return round_36(cb(v)); }
EXPORT uint64_t size_36(void) { return sizeof(struct Bytes36) * 256 + _Alignof(struct Bytes36); }
struct Bytes37 { uint8_t data[37]; };
EXPORT struct Bytes37 round_37(struct Bytes37 v) { v.data[0] += 1; v.data[36] += 2; return v; }
EXPORT struct Bytes37 apply_37(struct Bytes37 (*cb)(struct Bytes37), struct Bytes37 v) { return round_37(cb(v)); }
EXPORT uint64_t size_37(void) { return sizeof(struct Bytes37) * 256 + _Alignof(struct Bytes37); }
struct Bytes38 { uint8_t data[38]; };
EXPORT struct Bytes38 round_38(struct Bytes38 v) { v.data[0] += 1; v.data[37] += 2; return v; }
EXPORT struct Bytes38 apply_38(struct Bytes38 (*cb)(struct Bytes38), struct Bytes38 v) { return round_38(cb(v)); }
EXPORT uint64_t size_38(void) { return sizeof(struct Bytes38) * 256 + _Alignof(struct Bytes38); }
struct Bytes39 { uint8_t data[39]; };
EXPORT struct Bytes39 round_39(struct Bytes39 v) { v.data[0] += 1; v.data[38] += 2; return v; }
EXPORT struct Bytes39 apply_39(struct Bytes39 (*cb)(struct Bytes39), struct Bytes39 v) { return round_39(cb(v)); }
EXPORT uint64_t size_39(void) { return sizeof(struct Bytes39) * 256 + _Alignof(struct Bytes39); }
struct Bytes40 { uint8_t data[40]; };
EXPORT struct Bytes40 round_40(struct Bytes40 v) { v.data[0] += 1; v.data[39] += 2; return v; }
EXPORT struct Bytes40 apply_40(struct Bytes40 (*cb)(struct Bytes40), struct Bytes40 v) { return round_40(cb(v)); }
EXPORT uint64_t size_40(void) { return sizeof(struct Bytes40) * 256 + _Alignof(struct Bytes40); }
struct Bytes41 { uint8_t data[41]; };
EXPORT struct Bytes41 round_41(struct Bytes41 v) { v.data[0] += 1; v.data[40] += 2; return v; }
EXPORT struct Bytes41 apply_41(struct Bytes41 (*cb)(struct Bytes41), struct Bytes41 v) { return round_41(cb(v)); }
EXPORT uint64_t size_41(void) { return sizeof(struct Bytes41) * 256 + _Alignof(struct Bytes41); }
struct Bytes42 { uint8_t data[42]; };
EXPORT struct Bytes42 round_42(struct Bytes42 v) { v.data[0] += 1; v.data[41] += 2; return v; }
EXPORT struct Bytes42 apply_42(struct Bytes42 (*cb)(struct Bytes42), struct Bytes42 v) { return round_42(cb(v)); }
EXPORT uint64_t size_42(void) { return sizeof(struct Bytes42) * 256 + _Alignof(struct Bytes42); }
struct Bytes43 { uint8_t data[43]; };
EXPORT struct Bytes43 round_43(struct Bytes43 v) { v.data[0] += 1; v.data[42] += 2; return v; }
EXPORT struct Bytes43 apply_43(struct Bytes43 (*cb)(struct Bytes43), struct Bytes43 v) { return round_43(cb(v)); }
EXPORT uint64_t size_43(void) { return sizeof(struct Bytes43) * 256 + _Alignof(struct Bytes43); }
struct Bytes44 { uint8_t data[44]; };
EXPORT struct Bytes44 round_44(struct Bytes44 v) { v.data[0] += 1; v.data[43] += 2; return v; }
EXPORT struct Bytes44 apply_44(struct Bytes44 (*cb)(struct Bytes44), struct Bytes44 v) { return round_44(cb(v)); }
EXPORT uint64_t size_44(void) { return sizeof(struct Bytes44) * 256 + _Alignof(struct Bytes44); }
struct Bytes45 { uint8_t data[45]; };
EXPORT struct Bytes45 round_45(struct Bytes45 v) { v.data[0] += 1; v.data[44] += 2; return v; }
EXPORT struct Bytes45 apply_45(struct Bytes45 (*cb)(struct Bytes45), struct Bytes45 v) { return round_45(cb(v)); }
EXPORT uint64_t size_45(void) { return sizeof(struct Bytes45) * 256 + _Alignof(struct Bytes45); }
struct Bytes46 { uint8_t data[46]; };
EXPORT struct Bytes46 round_46(struct Bytes46 v) { v.data[0] += 1; v.data[45] += 2; return v; }
EXPORT struct Bytes46 apply_46(struct Bytes46 (*cb)(struct Bytes46), struct Bytes46 v) { return round_46(cb(v)); }
EXPORT uint64_t size_46(void) { return sizeof(struct Bytes46) * 256 + _Alignof(struct Bytes46); }
struct Bytes47 { uint8_t data[47]; };
EXPORT struct Bytes47 round_47(struct Bytes47 v) { v.data[0] += 1; v.data[46] += 2; return v; }
EXPORT struct Bytes47 apply_47(struct Bytes47 (*cb)(struct Bytes47), struct Bytes47 v) { return round_47(cb(v)); }
EXPORT uint64_t size_47(void) { return sizeof(struct Bytes47) * 256 + _Alignof(struct Bytes47); }
struct Bytes48 { uint8_t data[48]; };
EXPORT struct Bytes48 round_48(struct Bytes48 v) { v.data[0] += 1; v.data[47] += 2; return v; }
EXPORT struct Bytes48 apply_48(struct Bytes48 (*cb)(struct Bytes48), struct Bytes48 v) { return round_48(cb(v)); }
EXPORT uint64_t size_48(void) { return sizeof(struct Bytes48) * 256 + _Alignof(struct Bytes48); }
struct Bytes49 { uint8_t data[49]; };
EXPORT struct Bytes49 round_49(struct Bytes49 v) { v.data[0] += 1; v.data[48] += 2; return v; }
EXPORT struct Bytes49 apply_49(struct Bytes49 (*cb)(struct Bytes49), struct Bytes49 v) { return round_49(cb(v)); }
EXPORT uint64_t size_49(void) { return sizeof(struct Bytes49) * 256 + _Alignof(struct Bytes49); }
struct Bytes50 { uint8_t data[50]; };
EXPORT struct Bytes50 round_50(struct Bytes50 v) { v.data[0] += 1; v.data[49] += 2; return v; }
EXPORT struct Bytes50 apply_50(struct Bytes50 (*cb)(struct Bytes50), struct Bytes50 v) { return round_50(cb(v)); }
EXPORT uint64_t size_50(void) { return sizeof(struct Bytes50) * 256 + _Alignof(struct Bytes50); }
struct Bytes51 { uint8_t data[51]; };
EXPORT struct Bytes51 round_51(struct Bytes51 v) { v.data[0] += 1; v.data[50] += 2; return v; }
EXPORT struct Bytes51 apply_51(struct Bytes51 (*cb)(struct Bytes51), struct Bytes51 v) { return round_51(cb(v)); }
EXPORT uint64_t size_51(void) { return sizeof(struct Bytes51) * 256 + _Alignof(struct Bytes51); }
struct Bytes52 { uint8_t data[52]; };
EXPORT struct Bytes52 round_52(struct Bytes52 v) { v.data[0] += 1; v.data[51] += 2; return v; }
EXPORT struct Bytes52 apply_52(struct Bytes52 (*cb)(struct Bytes52), struct Bytes52 v) { return round_52(cb(v)); }
EXPORT uint64_t size_52(void) { return sizeof(struct Bytes52) * 256 + _Alignof(struct Bytes52); }
struct Bytes53 { uint8_t data[53]; };
EXPORT struct Bytes53 round_53(struct Bytes53 v) { v.data[0] += 1; v.data[52] += 2; return v; }
EXPORT struct Bytes53 apply_53(struct Bytes53 (*cb)(struct Bytes53), struct Bytes53 v) { return round_53(cb(v)); }
EXPORT uint64_t size_53(void) { return sizeof(struct Bytes53) * 256 + _Alignof(struct Bytes53); }
struct Bytes54 { uint8_t data[54]; };
EXPORT struct Bytes54 round_54(struct Bytes54 v) { v.data[0] += 1; v.data[53] += 2; return v; }
EXPORT struct Bytes54 apply_54(struct Bytes54 (*cb)(struct Bytes54), struct Bytes54 v) { return round_54(cb(v)); }
EXPORT uint64_t size_54(void) { return sizeof(struct Bytes54) * 256 + _Alignof(struct Bytes54); }
struct Bytes55 { uint8_t data[55]; };
EXPORT struct Bytes55 round_55(struct Bytes55 v) { v.data[0] += 1; v.data[54] += 2; return v; }
EXPORT struct Bytes55 apply_55(struct Bytes55 (*cb)(struct Bytes55), struct Bytes55 v) { return round_55(cb(v)); }
EXPORT uint64_t size_55(void) { return sizeof(struct Bytes55) * 256 + _Alignof(struct Bytes55); }
struct Bytes56 { uint8_t data[56]; };
EXPORT struct Bytes56 round_56(struct Bytes56 v) { v.data[0] += 1; v.data[55] += 2; return v; }
EXPORT struct Bytes56 apply_56(struct Bytes56 (*cb)(struct Bytes56), struct Bytes56 v) { return round_56(cb(v)); }
EXPORT uint64_t size_56(void) { return sizeof(struct Bytes56) * 256 + _Alignof(struct Bytes56); }
struct Bytes57 { uint8_t data[57]; };
EXPORT struct Bytes57 round_57(struct Bytes57 v) { v.data[0] += 1; v.data[56] += 2; return v; }
EXPORT struct Bytes57 apply_57(struct Bytes57 (*cb)(struct Bytes57), struct Bytes57 v) { return round_57(cb(v)); }
EXPORT uint64_t size_57(void) { return sizeof(struct Bytes57) * 256 + _Alignof(struct Bytes57); }
struct Bytes58 { uint8_t data[58]; };
EXPORT struct Bytes58 round_58(struct Bytes58 v) { v.data[0] += 1; v.data[57] += 2; return v; }
EXPORT struct Bytes58 apply_58(struct Bytes58 (*cb)(struct Bytes58), struct Bytes58 v) { return round_58(cb(v)); }
EXPORT uint64_t size_58(void) { return sizeof(struct Bytes58) * 256 + _Alignof(struct Bytes58); }
struct Bytes59 { uint8_t data[59]; };
EXPORT struct Bytes59 round_59(struct Bytes59 v) { v.data[0] += 1; v.data[58] += 2; return v; }
EXPORT struct Bytes59 apply_59(struct Bytes59 (*cb)(struct Bytes59), struct Bytes59 v) { return round_59(cb(v)); }
EXPORT uint64_t size_59(void) { return sizeof(struct Bytes59) * 256 + _Alignof(struct Bytes59); }
struct Bytes60 { uint8_t data[60]; };
EXPORT struct Bytes60 round_60(struct Bytes60 v) { v.data[0] += 1; v.data[59] += 2; return v; }
EXPORT struct Bytes60 apply_60(struct Bytes60 (*cb)(struct Bytes60), struct Bytes60 v) { return round_60(cb(v)); }
EXPORT uint64_t size_60(void) { return sizeof(struct Bytes60) * 256 + _Alignof(struct Bytes60); }
struct Bytes61 { uint8_t data[61]; };
EXPORT struct Bytes61 round_61(struct Bytes61 v) { v.data[0] += 1; v.data[60] += 2; return v; }
EXPORT struct Bytes61 apply_61(struct Bytes61 (*cb)(struct Bytes61), struct Bytes61 v) { return round_61(cb(v)); }
EXPORT uint64_t size_61(void) { return sizeof(struct Bytes61) * 256 + _Alignof(struct Bytes61); }
struct Bytes62 { uint8_t data[62]; };
EXPORT struct Bytes62 round_62(struct Bytes62 v) { v.data[0] += 1; v.data[61] += 2; return v; }
EXPORT struct Bytes62 apply_62(struct Bytes62 (*cb)(struct Bytes62), struct Bytes62 v) { return round_62(cb(v)); }
EXPORT uint64_t size_62(void) { return sizeof(struct Bytes62) * 256 + _Alignof(struct Bytes62); }
struct Bytes63 { uint8_t data[63]; };
EXPORT struct Bytes63 round_63(struct Bytes63 v) { v.data[0] += 1; v.data[62] += 2; return v; }
EXPORT struct Bytes63 apply_63(struct Bytes63 (*cb)(struct Bytes63), struct Bytes63 v) { return round_63(cb(v)); }
EXPORT uint64_t size_63(void) { return sizeof(struct Bytes63) * 256 + _Alignof(struct Bytes63); }
struct Bytes64 { uint8_t data[64]; };
EXPORT struct Bytes64 round_64(struct Bytes64 v) { v.data[0] += 1; v.data[63] += 2; return v; }
EXPORT struct Bytes64 apply_64(struct Bytes64 (*cb)(struct Bytes64), struct Bytes64 v) { return round_64(cb(v)); }
EXPORT uint64_t size_64(void) { return sizeof(struct Bytes64) * 256 + _Alignof(struct Bytes64); }
struct Floats { float data[3]; };
struct Mixed { double d; int32_t i; };
struct Nested { struct Mixed mixed; struct Floats floats; int64_t tail; };
EXPORT struct Floats floats(struct Floats v) { v.data[2] += 3; return v; }
EXPORT struct Mixed mixed(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f, struct Mixed v) { v.i += (int32_t)(a+b+c+d+e+f); v.d += 0.5; return v; }
EXPORT struct Nested nested(struct Nested (*cb)(struct Nested), struct Nested v) { v = cb(v); v.tail += 1; return v; }
union Number { uint32_t i; float f; uint64_t wide; };
#pragma pack(push, 1)
struct Packed { uint8_t tag; int32_t value; };
#pragma pack(pop)
EXPORT union Number number(union Number v) { v.i += 1; return v; }
EXPORT struct Packed packed(struct Packed v) { v.value += v.tag; return v; }
EXPORT uint64_t packed_layout(void) { return sizeof(struct Packed)*65536 + _Alignof(struct Packed)*256 + offsetof(struct Packed, value); }
struct Foreign { void (*callback)(void *); void (*cleanup)(void *); void *userdata; };
#ifdef _WIN32
static DWORD WINAPI foreign_main(void *p) {
#else
static void *foreign_main(void *p) {
#endif
    struct Foreign *f = (struct Foreign *)p;
    f->callback(f->userdata); f->callback(f->userdata); f->cleanup(f->userdata);
    return 0;
}
EXPORT int run_foreign(void (*callback)(void *), void (*cleanup)(void *), void *userdata) {
    struct Foreign f = { callback, cleanup, userdata };
#ifdef _WIN32
    HANDLE thread = CreateThread(NULL, 0, foreign_main, &f, 0, NULL);
    if (!thread) return 1;
    WaitForSingleObject(thread, INFINITE); CloseHandle(thread);
#else
    pthread_t thread;
    if (pthread_create(&thread, NULL, foreign_main, &f)) return 1;
    if (pthread_join(thread, NULL)) return 2;
#endif
    return 0;
}

EXPORT int reenter(int (*callback)(void *, int), void *userdata, int depth) { return callback(userdata, depth); }

EXPORT double promoted(int tag, ...) {
    va_list args; va_start(args, tag);
    int n = va_arg(args, int); double f = va_arg(args, double);
    va_end(args); return tag + n + f;
}

EXPORT struct Floats apply_floats(struct Floats (*callback)(struct Floats), struct Floats value) { return callback(value); }
EXPORT struct Mixed apply_mixed(struct Mixed (*callback)(struct Mixed), struct Mixed value) { return callback(value); }
