; ModuleID = 'heap.c'
source_filename = "heap.c"
target datalayout = "e-m:e-p:32:32-p10:8:8-p20:8:8-i64:64-i128:128-n32:64-S128-ni:1:10:20"
target triple = "wasm32-unknown-unknown"

@free_head = internal unnamed_addr global i32 0, align 4
@begin = internal unnamed_addr global i32 0, align 4
@end = internal unnamed_addr global i32 0, align 4
@__heap_base = external global i8, align 1
@last = internal unnamed_addr global i32 0, align 4
@llvm.used = appending global [2 x ptr] [ptr @carrot_alloc, ptr @carrot_free], section "llvm.metadata"

; Function Attrs: nofree norecurse nosync nounwind
define hidden ptr @malloc(i32 noundef %0) local_unnamed_addr #0 {
  %2 = icmp ugt i32 %0, 2147418080
  %3 = add nuw nsw i32 %0, 31
  %4 = and i32 %3, 2147483632
  %5 = tail call i32 @llvm.umax.i32(i32 %4, i32 32)
  %6 = select i1 %2, i32 0, i32 %5
  br i1 %2, label %127, label %7

7:                                                ; preds = %1
  %8 = load i32, ptr @begin, align 4, !tbaa !5
  %9 = icmp eq i32 %8, 0
  br i1 %9, label %10, label %35

10:                                               ; preds = %7
  %11 = tail call i32 @llvm.wasm.memory.size.i32(i32 0)
  %12 = icmp ugt i32 ptrtoint (ptr @__heap_base to i32), 2147418111
  %13 = icmp ugt i32 %11, 32767
  %14 = select i1 %12, i1 true, i1 %13
  br i1 %14, label %127, label %15

15:                                               ; preds = %10
  %16 = and i32 add (i32 ptrtoint (ptr @__heap_base to i32), i32 15), 2147483632
  store i32 %16, ptr @begin, align 4, !tbaa !5
  %17 = shl nuw nsw i32 %11, 16
  store i32 %17, ptr @end, align 4, !tbaa !5
  %18 = icmp samesign ult i32 %17, %16
  br i1 %18, label %127, label %19

19:                                               ; preds = %15
  %20 = sub nuw nsw i32 %17, %16
  %21 = icmp samesign ult i32 %20, 32
  br i1 %21, label %22, label %23

22:                                               ; preds = %19
  store i32 %17, ptr @begin, align 4, !tbaa !5
  br label %35

23:                                               ; preds = %19
  %24 = inttoptr i32 %16 to ptr
  %25 = getelementptr inbounds nuw i8, ptr %24, i32 4
  store i32 0, ptr %25, align 4, !tbaa !6
  store i32 %20, ptr %24, align 16, !tbaa !8
  %26 = load i32, ptr @begin, align 4, !tbaa !5
  store i32 %26, ptr @last, align 4, !tbaa !5
  %27 = getelementptr inbounds nuw i8, ptr %24, i32 12
  store i32 0, ptr %27, align 4, !tbaa !9
  %28 = load i32, ptr @free_head, align 4, !tbaa !5
  %29 = getelementptr inbounds nuw i8, ptr %24, i32 8
  store i32 %28, ptr %29, align 8, !tbaa !10
  %30 = icmp eq i32 %28, 0
  br i1 %30, label %34, label %31

31:                                               ; preds = %23
  %32 = inttoptr i32 %28 to ptr
  %33 = getelementptr inbounds nuw i8, ptr %32, i32 12
  store i32 %16, ptr %33, align 4, !tbaa !9
  br label %34

34:                                               ; preds = %31, %23
  store i32 %16, ptr @free_head, align 4, !tbaa !5
  br label %37

35:                                               ; preds = %22, %7
  %36 = load i32, ptr @free_head, align 4, !tbaa !5
  br label %37

37:                                               ; preds = %35, %34
  %38 = phi i32 [ %36, %35 ], [ %16, %34 ]
  %39 = icmp eq i32 %38, 0
  br i1 %39, label %50, label %40

40:                                               ; preds = %37, %46
  %41 = phi i32 [ %48, %46 ], [ %38, %37 ]
  %42 = inttoptr i32 %41 to ptr
  %43 = load i32, ptr %42, align 4, !tbaa !8
  %44 = and i32 %43, -16
  %45 = icmp ult i32 %44, %6
  br i1 %45, label %46, label %107

46:                                               ; preds = %40
  %47 = getelementptr inbounds nuw i8, ptr %42, i32 8
  %48 = load i32, ptr %47, align 4, !tbaa !5
  %49 = icmp eq i32 %48, 0
  br i1 %49, label %50, label %40, !llvm.loop !11

50:                                               ; preds = %46, %37
  %51 = load i32, ptr @last, align 4, !tbaa !5
  %52 = icmp eq i32 %51, 0
  br i1 %52, label %60, label %53

53:                                               ; preds = %50
  %54 = inttoptr i32 %51 to ptr
  %55 = load i32, ptr %54, align 4, !tbaa !8
  %56 = and i32 %55, 1
  %57 = icmp eq i32 %56, 0
  br i1 %57, label %58, label %60

58:                                               ; preds = %53
  %59 = and i32 %55, -16
  br label %60

60:                                               ; preds = %58, %53, %50
  %61 = phi i1 [ false, %58 ], [ true, %53 ], [ true, %50 ]
  %62 = phi ptr [ %54, %58 ], [ null, %53 ], [ null, %50 ]
  %63 = phi i32 [ %59, %58 ], [ 0, %53 ], [ 0, %50 ]
  %64 = add nuw nsw i32 %6, 65520
  %65 = sub i32 %64, %63
  %66 = lshr i32 %65, 16
  %67 = load i32, ptr @end, align 4, !tbaa !5
  %68 = sub i32 2147418112, %67
  %69 = lshr i32 %68, 16
  %70 = icmp samesign ugt i32 %66, %69
  br i1 %70, label %127, label %71

71:                                               ; preds = %60
  %72 = lshr i32 %67, 18
  %73 = tail call i32 @llvm.umin.i32(i32 %72, i32 16)
  %74 = add nuw nsw i32 %73, %66
  %75 = tail call i32 @llvm.umin.i32(i32 %74, i32 %69)
  %76 = tail call i32 @llvm.wasm.memory.grow.i32(i32 0, i32 %75)
  %77 = icmp eq i32 %76, -1
  br i1 %77, label %78, label %83

78:                                               ; preds = %71
  %79 = icmp eq i32 %75, %66
  br i1 %79, label %127, label %80

80:                                               ; preds = %78
  %81 = tail call i32 @llvm.wasm.memory.grow.i32(i32 0, i32 %66)
  %82 = icmp eq i32 %81, -1
  br i1 %82, label %127, label %83

83:                                               ; preds = %80, %71
  %84 = phi i32 [ %66, %80 ], [ %75, %71 ]
  %85 = shl nuw i32 %84, 16
  %86 = add i32 %85, %67
  store i32 %86, ptr @end, align 4, !tbaa !5
  br i1 %61, label %90, label %87

87:                                               ; preds = %83
  %88 = load i32, ptr %62, align 4, !tbaa !8
  %89 = add i32 %88, %85
  store i32 %89, ptr %62, align 4, !tbaa !8
  br label %107

90:                                               ; preds = %83
  %91 = inttoptr i32 %67 to ptr
  br i1 %52, label %96, label %92

92:                                               ; preds = %90
  %93 = inttoptr i32 %51 to ptr
  %94 = load i32, ptr %93, align 4, !tbaa !8
  %95 = and i32 %94, -16
  br label %96

96:                                               ; preds = %92, %90
  %97 = phi i32 [ %95, %92 ], [ 0, %90 ]
  %98 = getelementptr inbounds nuw i8, ptr %91, i32 4
  store i32 %97, ptr %98, align 4, !tbaa !6
  store i32 %85, ptr %91, align 4, !tbaa !8
  store i32 %67, ptr @last, align 4, !tbaa !5
  %99 = getelementptr inbounds nuw i8, ptr %91, i32 12
  store i32 0, ptr %99, align 4, !tbaa !9
  %100 = load i32, ptr @free_head, align 4, !tbaa !5
  %101 = getelementptr inbounds nuw i8, ptr %91, i32 8
  store i32 %100, ptr %101, align 4, !tbaa !10
  %102 = icmp eq i32 %100, 0
  br i1 %102, label %106, label %103

103:                                              ; preds = %96
  %104 = inttoptr i32 %100 to ptr
  %105 = getelementptr inbounds nuw i8, ptr %104, i32 12
  store i32 %67, ptr %105, align 4, !tbaa !9
  br label %106

106:                                              ; preds = %103, %96
  store i32 %67, ptr @free_head, align 4, !tbaa !5
  br label %107

107:                                              ; preds = %40, %87, %106
  %108 = phi ptr [ %62, %87 ], [ %91, %106 ], [ %42, %40 ]
  %109 = getelementptr inbounds nuw i8, ptr %108, i32 8
  %110 = load i32, ptr %109, align 4, !tbaa !10
  %111 = getelementptr inbounds nuw i8, ptr %108, i32 12
  %112 = load i32, ptr %111, align 4, !tbaa !9
  %113 = icmp eq i32 %112, 0
  br i1 %113, label %117, label %114

114:                                              ; preds = %107
  %115 = inttoptr i32 %112 to ptr
  %116 = getelementptr inbounds nuw i8, ptr %115, i32 8
  store i32 %110, ptr %116, align 4, !tbaa !10
  br label %118

117:                                              ; preds = %107
  store i32 %110, ptr @free_head, align 4, !tbaa !5
  br label %118

118:                                              ; preds = %117, %114
  %119 = icmp eq i32 %110, 0
  br i1 %119, label %123, label %120

120:                                              ; preds = %118
  %121 = inttoptr i32 %110 to ptr
  %122 = getelementptr inbounds nuw i8, ptr %121, i32 12
  store i32 %112, ptr %122, align 4, !tbaa !9
  br label %123

123:                                              ; preds = %118, %120
  tail call fastcc void @use_span(ptr noundef %108, i32 noundef %6) #11
  %124 = ptrtoint ptr %108 to i32
  %125 = add i32 %124, 16
  %126 = inttoptr i32 %125 to ptr
  br label %127

127:                                              ; preds = %78, %80, %60, %10, %15, %123, %1
  %128 = phi ptr [ null, %1 ], [ null, %10 ], [ %126, %123 ], [ null, %15 ], [ null, %60 ], [ null, %80 ], [ null, %78 ]
  ret ptr %128
}

; Function Attrs: mustprogress nofree norecurse nosync nounwind willreturn memory(readwrite, inaccessiblemem: none, target_mem: none)
define internal fastcc void @use_span(ptr noundef nonnull %0, i32 noundef range(i32 1, 0) %1) unnamed_addr #1 {
  %3 = load i32, ptr %0, align 4, !tbaa !8
  %4 = and i32 %3, -16
  %5 = sub i32 %4, %1
  %6 = icmp ult i32 %5, 32
  %7 = ptrtoint ptr %0 to i32
  br i1 %6, label %8, label %17

8:                                                ; preds = %2
  %9 = or disjoint i32 %4, 1
  store i32 %9, ptr %0, align 4, !tbaa !8
  %10 = add i32 %4, %7
  %11 = load i32, ptr @end, align 4, !tbaa !5
  %12 = icmp ult i32 %10, %11
  br i1 %12, label %13, label %16

13:                                               ; preds = %8
  %14 = inttoptr i32 %10 to ptr
  %15 = getelementptr inbounds nuw i8, ptr %14, i32 4
  store i32 %4, ptr %15, align 4, !tbaa !6
  br label %72

16:                                               ; preds = %8
  store i32 %7, ptr @last, align 4, !tbaa !5
  br label %72

17:                                               ; preds = %2
  %18 = or i32 %1, 1
  store i32 %18, ptr %0, align 4, !tbaa !8
  %19 = add i32 %1, %7
  %20 = inttoptr i32 %19 to ptr
  %21 = getelementptr inbounds nuw i8, ptr %20, i32 4
  store i32 %1, ptr %21, align 4, !tbaa !6
  store i32 %5, ptr %20, align 4, !tbaa !8
  %22 = and i32 %5, -16
  %23 = add i32 %22, %19
  %24 = load i32, ptr @end, align 4, !tbaa !5
  %25 = icmp ult i32 %23, %24
  br i1 %25, label %26, label %55

26:                                               ; preds = %17
  %27 = inttoptr i32 %23 to ptr
  %28 = load i32, ptr %27, align 4, !tbaa !8
  %29 = and i32 %28, 1
  %30 = icmp eq i32 %29, 0
  br i1 %30, label %31, label %55

31:                                               ; preds = %26
  %32 = getelementptr inbounds nuw i8, ptr %27, i32 8
  %33 = load i32, ptr %32, align 4, !tbaa !10
  %34 = getelementptr inbounds nuw i8, ptr %27, i32 12
  %35 = load i32, ptr %34, align 4, !tbaa !9
  %36 = icmp eq i32 %35, 0
  br i1 %36, label %40, label %37

37:                                               ; preds = %31
  %38 = inttoptr i32 %35 to ptr
  %39 = getelementptr inbounds nuw i8, ptr %38, i32 8
  store i32 %33, ptr %39, align 4, !tbaa !10
  br label %41

40:                                               ; preds = %31
  store i32 %33, ptr @free_head, align 4, !tbaa !5
  br label %41

41:                                               ; preds = %40, %37
  %42 = icmp eq i32 %33, 0
  br i1 %42, label %46, label %43

43:                                               ; preds = %41
  %44 = inttoptr i32 %33 to ptr
  %45 = getelementptr inbounds nuw i8, ptr %44, i32 12
  store i32 %35, ptr %45, align 4, !tbaa !9
  br label %46

46:                                               ; preds = %43, %41
  %47 = load i32, ptr %20, align 4, !tbaa !8
  %48 = and i32 %47, 1
  %49 = and i32 %47, -16
  %50 = load i32, ptr %27, align 4, !tbaa !8
  %51 = and i32 %50, -16
  %52 = add i32 %51, %49
  %53 = or disjoint i32 %52, %48
  store i32 %53, ptr %20, align 4, !tbaa !8
  %54 = add i32 %52, %19
  br label %55

55:                                               ; preds = %46, %26, %17
  %56 = phi i32 [ %54, %46 ], [ %23, %26 ], [ %23, %17 ]
  %57 = phi i32 [ %52, %46 ], [ %22, %26 ], [ %22, %17 ]
  %58 = icmp ult i32 %56, %24
  br i1 %58, label %59, label %62

59:                                               ; preds = %55
  %60 = inttoptr i32 %56 to ptr
  %61 = getelementptr inbounds nuw i8, ptr %60, i32 4
  store i32 %57, ptr %61, align 4, !tbaa !6
  br label %63

62:                                               ; preds = %55
  store i32 %19, ptr @last, align 4, !tbaa !5
  br label %63

63:                                               ; preds = %59, %62
  %64 = getelementptr inbounds nuw i8, ptr %20, i32 12
  store i32 0, ptr %64, align 4, !tbaa !9
  %65 = load i32, ptr @free_head, align 4, !tbaa !5
  %66 = getelementptr inbounds nuw i8, ptr %20, i32 8
  store i32 %65, ptr %66, align 4, !tbaa !10
  %67 = icmp eq i32 %65, 0
  br i1 %67, label %71, label %68

68:                                               ; preds = %63
  %69 = inttoptr i32 %65 to ptr
  %70 = getelementptr inbounds nuw i8, ptr %69, i32 12
  store i32 %19, ptr %70, align 4, !tbaa !9
  br label %71

71:                                               ; preds = %63, %68
  store i32 %19, ptr @free_head, align 4, !tbaa !5
  br label %72

72:                                               ; preds = %16, %13, %71
  ret void
}

; Function Attrs: mustprogress nofree norecurse nosync nounwind willreturn memory(readwrite, inaccessiblemem: none, target_mem: none)
define hidden void @free(ptr noundef %0) local_unnamed_addr #1 {
  %2 = ptrtoint ptr %0 to i32
  %3 = load i32, ptr @begin, align 4, !tbaa !5
  %4 = icmp ne i32 %3, 0
  %5 = add nuw nsw i32 %3, 16
  %6 = icmp ule i32 %5, %2
  %7 = select i1 %4, i1 %6, i1 false
  %8 = load i32, ptr @end, align 4
  %9 = icmp ugt i32 %8, %2
  %10 = select i1 %7, i1 %9, i1 false
  %11 = and i32 %2, 15
  %12 = icmp eq i32 %11, 0
  %13 = and i1 %12, %10
  br i1 %13, label %14, label %114

14:                                               ; preds = %1
  %15 = add i32 %2, -16
  %16 = inttoptr i32 %15 to ptr
  %17 = load i32, ptr %16, align 4, !tbaa !8
  %18 = and i32 %17, 1
  %19 = icmp eq i32 %18, 0
  %20 = icmp ult i32 %17, 32
  %21 = or i1 %20, %19
  br i1 %21, label %114, label %22

22:                                               ; preds = %14
  %23 = and i32 %17, -16
  %24 = sub i32 %8, %15
  %25 = icmp ugt i32 %23, %24
  br i1 %25, label %114, label %26

26:                                               ; preds = %22
  store i32 %23, ptr %16, align 4, !tbaa !8
  %27 = getelementptr inbounds nuw i8, ptr %16, i32 4
  %28 = load i32, ptr %27, align 4, !tbaa !6
  %29 = icmp eq i32 %28, 0
  br i1 %29, label %61, label %30

30:                                               ; preds = %26
  %31 = load i32, ptr @begin, align 4, !tbaa !5
  %32 = sub i32 %15, %31
  %33 = icmp ugt i32 %28, %32
  br i1 %33, label %61, label %34

34:                                               ; preds = %30
  %35 = sub i32 %15, %28
  %36 = inttoptr i32 %35 to ptr
  %37 = load i32, ptr %36, align 4, !tbaa !8
  %38 = and i32 %37, 1
  %39 = icmp eq i32 %38, 0
  br i1 %39, label %40, label %61

40:                                               ; preds = %34
  %41 = getelementptr inbounds nuw i8, ptr %36, i32 8
  %42 = load i32, ptr %41, align 4, !tbaa !10
  %43 = getelementptr inbounds nuw i8, ptr %36, i32 12
  %44 = load i32, ptr %43, align 4, !tbaa !9
  %45 = icmp eq i32 %44, 0
  br i1 %45, label %49, label %46

46:                                               ; preds = %40
  %47 = inttoptr i32 %44 to ptr
  %48 = getelementptr inbounds nuw i8, ptr %47, i32 8
  store i32 %42, ptr %48, align 4, !tbaa !10
  br label %50

49:                                               ; preds = %40
  store i32 %42, ptr @free_head, align 4, !tbaa !5
  br label %50

50:                                               ; preds = %49, %46
  %51 = icmp eq i32 %42, 0
  br i1 %51, label %55, label %52

52:                                               ; preds = %50
  %53 = inttoptr i32 %42 to ptr
  %54 = getelementptr inbounds nuw i8, ptr %53, i32 12
  store i32 %44, ptr %54, align 4, !tbaa !9
  br label %55

55:                                               ; preds = %50, %52
  %56 = load i32, ptr %36, align 4, !tbaa !8
  %57 = and i32 %56, -16
  %58 = load i32, ptr %16, align 4, !tbaa !8
  %59 = and i32 %58, -16
  %60 = add i32 %59, %57
  store i32 %60, ptr %36, align 4, !tbaa !8
  br label %61

61:                                               ; preds = %34, %55, %30, %26
  %62 = phi i32 [ %23, %26 ], [ %23, %30 ], [ %23, %34 ], [ %60, %55 ]
  %63 = phi ptr [ %16, %26 ], [ %16, %30 ], [ %16, %34 ], [ %36, %55 ]
  %64 = ptrtoint ptr %63 to i32
  %65 = add i32 %62, %64
  %66 = load i32, ptr @end, align 4, !tbaa !5
  %67 = icmp ult i32 %65, %66
  br i1 %67, label %68, label %97

68:                                               ; preds = %61
  %69 = inttoptr i32 %65 to ptr
  %70 = load i32, ptr %69, align 4, !tbaa !8
  %71 = and i32 %70, 1
  %72 = icmp eq i32 %71, 0
  br i1 %72, label %73, label %97

73:                                               ; preds = %68
  %74 = getelementptr inbounds nuw i8, ptr %69, i32 8
  %75 = load i32, ptr %74, align 4, !tbaa !10
  %76 = getelementptr inbounds nuw i8, ptr %69, i32 12
  %77 = load i32, ptr %76, align 4, !tbaa !9
  %78 = icmp eq i32 %77, 0
  br i1 %78, label %82, label %79

79:                                               ; preds = %73
  %80 = inttoptr i32 %77 to ptr
  %81 = getelementptr inbounds nuw i8, ptr %80, i32 8
  store i32 %75, ptr %81, align 4, !tbaa !10
  br label %83

82:                                               ; preds = %73
  store i32 %75, ptr @free_head, align 4, !tbaa !5
  br label %83

83:                                               ; preds = %82, %79
  %84 = icmp eq i32 %75, 0
  br i1 %84, label %88, label %85

85:                                               ; preds = %83
  %86 = inttoptr i32 %75 to ptr
  %87 = getelementptr inbounds nuw i8, ptr %86, i32 12
  store i32 %77, ptr %87, align 4, !tbaa !9
  br label %88

88:                                               ; preds = %85, %83
  %89 = load i32, ptr %63, align 4, !tbaa !8
  %90 = and i32 %89, 1
  %91 = and i32 %89, -16
  %92 = load i32, ptr %69, align 4, !tbaa !8
  %93 = and i32 %92, -16
  %94 = add i32 %93, %91
  %95 = or disjoint i32 %94, %90
  store i32 %95, ptr %63, align 4, !tbaa !8
  %96 = add i32 %94, %64
  br label %97

97:                                               ; preds = %88, %68, %61
  %98 = phi i32 [ %96, %88 ], [ %65, %68 ], [ %65, %61 ]
  %99 = phi i32 [ %94, %88 ], [ %62, %68 ], [ %62, %61 ]
  %100 = icmp ult i32 %98, %66
  br i1 %100, label %101, label %104

101:                                              ; preds = %97
  %102 = inttoptr i32 %98 to ptr
  %103 = getelementptr inbounds nuw i8, ptr %102, i32 4
  store i32 %99, ptr %103, align 4, !tbaa !6
  br label %105

104:                                              ; preds = %97
  store i32 %64, ptr @last, align 4, !tbaa !5
  br label %105

105:                                              ; preds = %101, %104
  %106 = getelementptr inbounds nuw i8, ptr %63, i32 12
  store i32 0, ptr %106, align 4, !tbaa !9
  %107 = load i32, ptr @free_head, align 4, !tbaa !5
  %108 = getelementptr inbounds nuw i8, ptr %63, i32 8
  store i32 %107, ptr %108, align 4, !tbaa !10
  %109 = icmp eq i32 %107, 0
  br i1 %109, label %113, label %110

110:                                              ; preds = %105
  %111 = inttoptr i32 %107 to ptr
  %112 = getelementptr inbounds nuw i8, ptr %111, i32 12
  store i32 %64, ptr %112, align 4, !tbaa !9
  br label %113

113:                                              ; preds = %105, %110
  store i32 %64, ptr @free_head, align 4, !tbaa !5
  br label %114

114:                                              ; preds = %22, %14, %1, %113
  ret void
}

; Function Attrs: mustprogress nofree norecurse nosync nounwind willreturn memory(readwrite, inaccessiblemem: none, target_mem: none)
define internal fastcc noundef ptr @merge_next(ptr noundef returned %0) unnamed_addr #1 {
  %2 = ptrtoint ptr %0 to i32
  %3 = load i32, ptr %0, align 4, !tbaa !8
  %4 = and i32 %3, -16
  %5 = add i32 %4, %2
  %6 = load i32, ptr @end, align 4, !tbaa !5
  %7 = icmp ult i32 %5, %6
  br i1 %7, label %8, label %37

8:                                                ; preds = %1
  %9 = inttoptr i32 %5 to ptr
  %10 = load i32, ptr %9, align 4, !tbaa !8
  %11 = and i32 %10, 1
  %12 = icmp eq i32 %11, 0
  br i1 %12, label %13, label %37

13:                                               ; preds = %8
  %14 = getelementptr inbounds nuw i8, ptr %9, i32 8
  %15 = load i32, ptr %14, align 4, !tbaa !10
  %16 = getelementptr inbounds nuw i8, ptr %9, i32 12
  %17 = load i32, ptr %16, align 4, !tbaa !9
  %18 = icmp eq i32 %17, 0
  br i1 %18, label %22, label %19

19:                                               ; preds = %13
  %20 = inttoptr i32 %17 to ptr
  %21 = getelementptr inbounds nuw i8, ptr %20, i32 8
  store i32 %15, ptr %21, align 4, !tbaa !10
  br label %23

22:                                               ; preds = %13
  store i32 %15, ptr @free_head, align 4, !tbaa !5
  br label %23

23:                                               ; preds = %22, %19
  %24 = icmp eq i32 %15, 0
  br i1 %24, label %28, label %25

25:                                               ; preds = %23
  %26 = inttoptr i32 %15 to ptr
  %27 = getelementptr inbounds nuw i8, ptr %26, i32 12
  store i32 %17, ptr %27, align 4, !tbaa !9
  br label %28

28:                                               ; preds = %23, %25
  %29 = load i32, ptr %0, align 4, !tbaa !8
  %30 = and i32 %29, 1
  %31 = and i32 %29, -16
  %32 = load i32, ptr %9, align 4, !tbaa !8
  %33 = and i32 %32, -16
  %34 = add i32 %33, %31
  %35 = or disjoint i32 %34, %30
  store i32 %35, ptr %0, align 4, !tbaa !8
  %36 = add i32 %34, %2
  br label %37

37:                                               ; preds = %28, %8, %1
  %38 = phi i32 [ %36, %28 ], [ %5, %8 ], [ %5, %1 ]
  %39 = phi i32 [ %34, %28 ], [ %4, %8 ], [ %4, %1 ]
  %40 = icmp ult i32 %38, %6
  br i1 %40, label %41, label %44

41:                                               ; preds = %37
  %42 = inttoptr i32 %38 to ptr
  %43 = getelementptr inbounds nuw i8, ptr %42, i32 4
  store i32 %39, ptr %43, align 4, !tbaa !6
  br label %45

44:                                               ; preds = %37
  store i32 %2, ptr @last, align 4, !tbaa !5
  br label %45

45:                                               ; preds = %41, %44
  ret ptr %0
}

; Function Attrs: nofree norecurse nosync nounwind memory(argmem: readwrite)
define hidden noundef ptr @memcpy(ptr nofree noundef returned writeonly captures(ret: address, provenance) %0, ptr nofree noundef readonly captures(none) %1, i32 noundef %2) local_unnamed_addr #2 {
  %4 = icmp eq i32 %2, 0
  br i1 %4, label %24, label %5

5:                                                ; preds = %3
  %6 = and i32 %2, 3
  %7 = icmp ult i32 %2, 4
  br i1 %7, label %12, label %8

8:                                                ; preds = %5
  %9 = and i32 %2, -4
  br label %25

10:                                               ; preds = %25
  %11 = icmp eq i32 %6, 0
  br i1 %11, label %24, label %12

12:                                               ; preds = %10, %5
  %13 = phi i32 [ 0, %5 ], [ %43, %10 ]
  %14 = icmp ne i32 %6, 0
  tail call void @llvm.assume(i1 %14)
  br label %15

15:                                               ; preds = %15, %12
  %16 = phi i32 [ %21, %15 ], [ %13, %12 ]
  %17 = phi i32 [ %22, %15 ], [ 0, %12 ]
  %18 = getelementptr inbounds nuw i8, ptr %1, i32 %16
  %19 = load i8, ptr %18, align 1, !tbaa !13
  %20 = getelementptr inbounds nuw i8, ptr %0, i32 %16
  store i8 %19, ptr %20, align 1, !tbaa !13
  %21 = add nuw i32 %16, 1
  %22 = add i32 %17, 1
  %23 = icmp eq i32 %22, %6
  br i1 %23, label %24, label %15, !llvm.loop !14

24:                                               ; preds = %10, %15, %3
  ret ptr %0

25:                                               ; preds = %25, %8
  %26 = phi i32 [ 0, %8 ], [ %43, %25 ]
  %27 = phi i32 [ 0, %8 ], [ %44, %25 ]
  %28 = getelementptr inbounds nuw i8, ptr %1, i32 %26
  %29 = load i8, ptr %28, align 1, !tbaa !13
  %30 = getelementptr inbounds nuw i8, ptr %0, i32 %26
  store i8 %29, ptr %30, align 1, !tbaa !13
  %31 = or disjoint i32 %26, 1
  %32 = getelementptr inbounds nuw i8, ptr %1, i32 %31
  %33 = load i8, ptr %32, align 1, !tbaa !13
  %34 = getelementptr inbounds nuw i8, ptr %0, i32 %31
  store i8 %33, ptr %34, align 1, !tbaa !13
  %35 = or disjoint i32 %26, 2
  %36 = getelementptr inbounds nuw i8, ptr %1, i32 %35
  %37 = load i8, ptr %36, align 1, !tbaa !13
  %38 = getelementptr inbounds nuw i8, ptr %0, i32 %35
  store i8 %37, ptr %38, align 1, !tbaa !13
  %39 = or disjoint i32 %26, 3
  %40 = getelementptr inbounds nuw i8, ptr %1, i32 %39
  %41 = load i8, ptr %40, align 1, !tbaa !13
  %42 = getelementptr inbounds nuw i8, ptr %0, i32 %39
  store i8 %41, ptr %42, align 1, !tbaa !13
  %43 = add nuw i32 %26, 4
  %44 = add i32 %27, 4
  %45 = icmp eq i32 %44, %9
  br i1 %45, label %10, label %25, !llvm.loop !16
}

; Function Attrs: nofree norecurse nosync nounwind memory(argmem: readwrite)
define hidden noundef ptr @memmove(ptr noundef returned %0, ptr noundef %1, i32 noundef %2) local_unnamed_addr #2 {
  %4 = ptrtoint ptr %0 to i32
  %5 = ptrtoint ptr %1 to i32
  %6 = icmp ugt ptr %0, %1
  %7 = sub i32 %4, %5
  %8 = icmp ult i32 %7, %2
  %9 = and i1 %6, %8
  br i1 %9, label %10, label %25

10:                                               ; preds = %3
  %11 = and i32 %2, 3
  %12 = icmp eq i32 %11, 0
  br i1 %12, label %22, label %13

13:                                               ; preds = %10, %13
  %14 = phi i32 [ %16, %13 ], [ %2, %10 ]
  %15 = phi i32 [ %20, %13 ], [ 0, %10 ]
  %16 = add i32 %14, -1
  %17 = getelementptr inbounds nuw i8, ptr %1, i32 %16
  %18 = load i8, ptr %17, align 1, !tbaa !13
  %19 = getelementptr inbounds nuw i8, ptr %0, i32 %16
  store i8 %18, ptr %19, align 1, !tbaa !13
  %20 = add i32 %15, 1
  %21 = icmp eq i32 %20, %11
  br i1 %21, label %22, label %13, !llvm.loop !17

22:                                               ; preds = %13, %10
  %23 = phi i32 [ %2, %10 ], [ %16, %13 ]
  %24 = icmp ult i32 %2, 4
  br i1 %24, label %86, label %53

25:                                               ; preds = %3
  %26 = icmp eq i32 %2, 0
  br i1 %26, label %86, label %27

27:                                               ; preds = %25
  %28 = and i32 %2, 3
  %29 = icmp ult i32 %2, 4
  br i1 %29, label %74, label %30

30:                                               ; preds = %27
  %31 = and i32 %2, -4
  br label %32

32:                                               ; preds = %32, %30
  %33 = phi i32 [ 0, %30 ], [ %50, %32 ]
  %34 = phi i32 [ 0, %30 ], [ %51, %32 ]
  %35 = getelementptr inbounds nuw i8, ptr %1, i32 %33
  %36 = load i8, ptr %35, align 1, !tbaa !13
  %37 = getelementptr inbounds nuw i8, ptr %0, i32 %33
  store i8 %36, ptr %37, align 1, !tbaa !13
  %38 = or disjoint i32 %33, 1
  %39 = getelementptr inbounds nuw i8, ptr %1, i32 %38
  %40 = load i8, ptr %39, align 1, !tbaa !13
  %41 = getelementptr inbounds nuw i8, ptr %0, i32 %38
  store i8 %40, ptr %41, align 1, !tbaa !13
  %42 = or disjoint i32 %33, 2
  %43 = getelementptr inbounds nuw i8, ptr %1, i32 %42
  %44 = load i8, ptr %43, align 1, !tbaa !13
  %45 = getelementptr inbounds nuw i8, ptr %0, i32 %42
  store i8 %44, ptr %45, align 1, !tbaa !13
  %46 = or disjoint i32 %33, 3
  %47 = getelementptr inbounds nuw i8, ptr %1, i32 %46
  %48 = load i8, ptr %47, align 1, !tbaa !13
  %49 = getelementptr inbounds nuw i8, ptr %0, i32 %46
  store i8 %48, ptr %49, align 1, !tbaa !13
  %50 = add nuw i32 %33, 4
  %51 = add i32 %34, 4
  %52 = icmp eq i32 %51, %31
  br i1 %52, label %72, label %32, !llvm.loop !18

53:                                               ; preds = %22, %53
  %54 = phi i32 [ %67, %53 ], [ %23, %22 ]
  %55 = add i32 %54, -1
  %56 = getelementptr inbounds nuw i8, ptr %1, i32 %55
  %57 = load i8, ptr %56, align 1, !tbaa !13
  %58 = getelementptr inbounds nuw i8, ptr %0, i32 %55
  store i8 %57, ptr %58, align 1, !tbaa !13
  %59 = add i32 %54, -2
  %60 = getelementptr inbounds nuw i8, ptr %1, i32 %59
  %61 = load i8, ptr %60, align 1, !tbaa !13
  %62 = getelementptr inbounds nuw i8, ptr %0, i32 %59
  store i8 %61, ptr %62, align 1, !tbaa !13
  %63 = add i32 %54, -3
  %64 = getelementptr inbounds nuw i8, ptr %1, i32 %63
  %65 = load i8, ptr %64, align 1, !tbaa !13
  %66 = getelementptr inbounds nuw i8, ptr %0, i32 %63
  store i8 %65, ptr %66, align 1, !tbaa !13
  %67 = add i32 %54, -4
  %68 = getelementptr inbounds nuw i8, ptr %1, i32 %67
  %69 = load i8, ptr %68, align 1, !tbaa !13
  %70 = getelementptr inbounds nuw i8, ptr %0, i32 %67
  store i8 %69, ptr %70, align 1, !tbaa !13
  %71 = icmp eq i32 %67, 0
  br i1 %71, label %86, label %53, !llvm.loop !19

72:                                               ; preds = %32
  %73 = icmp eq i32 %28, 0
  br i1 %73, label %86, label %74

74:                                               ; preds = %72, %27
  %75 = phi i32 [ 0, %27 ], [ %50, %72 ]
  %76 = icmp ne i32 %28, 0
  tail call void @llvm.assume(i1 %76)
  br label %77

77:                                               ; preds = %77, %74
  %78 = phi i32 [ %83, %77 ], [ %75, %74 ]
  %79 = phi i32 [ %84, %77 ], [ 0, %74 ]
  %80 = getelementptr inbounds nuw i8, ptr %1, i32 %78
  %81 = load i8, ptr %80, align 1, !tbaa !13
  %82 = getelementptr inbounds nuw i8, ptr %0, i32 %78
  store i8 %81, ptr %82, align 1, !tbaa !13
  %83 = add nuw i32 %78, 1
  %84 = add i32 %79, 1
  %85 = icmp eq i32 %84, %28
  br i1 %85, label %86, label %77, !llvm.loop !20

86:                                               ; preds = %72, %77, %22, %53, %25
  ret ptr %0
}

; Function Attrs: nofree norecurse nosync nounwind memory(argmem: write)
define hidden noundef ptr @memset(ptr nofree noundef returned writeonly captures(ret: address, provenance) %0, i32 noundef %1, i32 noundef %2) local_unnamed_addr #3 {
  %4 = icmp eq i32 %2, 0
  br i1 %4, label %23, label %5

5:                                                ; preds = %3
  %6 = trunc i32 %1 to i8
  %7 = and i32 %2, 7
  %8 = icmp ult i32 %2, 8
  br i1 %8, label %13, label %9

9:                                                ; preds = %5
  %10 = and i32 %2, -8
  br label %24

11:                                               ; preds = %24
  %12 = icmp eq i32 %7, 0
  br i1 %12, label %23, label %13

13:                                               ; preds = %11, %5
  %14 = phi i32 [ 0, %5 ], [ %42, %11 ]
  %15 = icmp ne i32 %7, 0
  tail call void @llvm.assume(i1 %15)
  br label %16

16:                                               ; preds = %16, %13
  %17 = phi i32 [ %14, %13 ], [ %20, %16 ]
  %18 = phi i32 [ 0, %13 ], [ %21, %16 ]
  %19 = getelementptr inbounds nuw i8, ptr %0, i32 %17
  store i8 %6, ptr %19, align 1, !tbaa !13
  %20 = add nuw i32 %17, 1
  %21 = add i32 %18, 1
  %22 = icmp eq i32 %21, %7
  br i1 %22, label %23, label %16, !llvm.loop !21

23:                                               ; preds = %11, %16, %3
  ret ptr %0

24:                                               ; preds = %24, %9
  %25 = phi i32 [ 0, %9 ], [ %42, %24 ]
  %26 = phi i32 [ 0, %9 ], [ %43, %24 ]
  %27 = getelementptr inbounds nuw i8, ptr %0, i32 %25
  store i8 %6, ptr %27, align 1, !tbaa !13
  %28 = getelementptr inbounds nuw i8, ptr %0, i32 %25
  %29 = getelementptr inbounds nuw i8, ptr %28, i32 1
  store i8 %6, ptr %29, align 1, !tbaa !13
  %30 = getelementptr inbounds nuw i8, ptr %0, i32 %25
  %31 = getelementptr inbounds nuw i8, ptr %30, i32 2
  store i8 %6, ptr %31, align 1, !tbaa !13
  %32 = getelementptr inbounds nuw i8, ptr %0, i32 %25
  %33 = getelementptr inbounds nuw i8, ptr %32, i32 3
  store i8 %6, ptr %33, align 1, !tbaa !13
  %34 = getelementptr inbounds nuw i8, ptr %0, i32 %25
  %35 = getelementptr inbounds nuw i8, ptr %34, i32 4
  store i8 %6, ptr %35, align 1, !tbaa !13
  %36 = getelementptr inbounds nuw i8, ptr %0, i32 %25
  %37 = getelementptr inbounds nuw i8, ptr %36, i32 5
  store i8 %6, ptr %37, align 1, !tbaa !13
  %38 = getelementptr inbounds nuw i8, ptr %0, i32 %25
  %39 = getelementptr inbounds nuw i8, ptr %38, i32 6
  store i8 %6, ptr %39, align 1, !tbaa !13
  %40 = getelementptr inbounds nuw i8, ptr %0, i32 %25
  %41 = getelementptr inbounds nuw i8, ptr %40, i32 7
  store i8 %6, ptr %41, align 1, !tbaa !13
  %42 = add nuw i32 %25, 8
  %43 = add i32 %26, 8
  %44 = icmp eq i32 %43, %10
  br i1 %44, label %11, label %24, !llvm.loop !22
}

; Function Attrs: nofree norecurse nosync nounwind memory(argmem: read)
define hidden range(i32 -255, 256) i32 @memcmp(ptr nofree noundef readonly captures(none) %0, ptr nofree noundef readonly captures(none) %1, i32 noundef %2) local_unnamed_addr #4 {
  %4 = icmp eq i32 %2, 0
  br i1 %4, label %19, label %8

5:                                                ; preds = %8
  %6 = add nuw i32 %9, 1
  %7 = icmp eq i32 %6, %2
  br i1 %7, label %19, label %8, !llvm.loop !23

8:                                                ; preds = %3, %5
  %9 = phi i32 [ %6, %5 ], [ 0, %3 ]
  %10 = getelementptr inbounds nuw i8, ptr %0, i32 %9
  %11 = load i8, ptr %10, align 1, !tbaa !13
  %12 = getelementptr inbounds nuw i8, ptr %1, i32 %9
  %13 = load i8, ptr %12, align 1, !tbaa !13
  %14 = icmp eq i8 %11, %13
  br i1 %14, label %5, label %15

15:                                               ; preds = %8
  %16 = zext i8 %13 to i32
  %17 = zext i8 %11 to i32
  %18 = sub nsw i32 %17, %16
  br label %19

19:                                               ; preds = %5, %3, %15
  %20 = phi i32 [ %18, %15 ], [ 0, %3 ], [ 0, %5 ]
  ret i32 %20
}

; Function Attrs: nofree norecurse nosync nounwind memory(argmem: read)
define hidden noundef ptr @memchr(ptr nofree noundef readonly captures(ret: address, provenance) %0, i32 noundef %1, i32 noundef %2) local_unnamed_addr #4 {
  %4 = icmp eq i32 %2, 0
  br i1 %4, label %15, label %5

5:                                                ; preds = %3
  %6 = trunc i32 %1 to i8
  br label %10

7:                                                ; preds = %10
  %8 = add nuw i32 %11, 1
  %9 = icmp eq i32 %8, %2
  br i1 %9, label %15, label %10, !llvm.loop !24

10:                                               ; preds = %5, %7
  %11 = phi i32 [ 0, %5 ], [ %8, %7 ]
  %12 = getelementptr inbounds nuw i8, ptr %0, i32 %11
  %13 = load i8, ptr %12, align 1, !tbaa !13
  %14 = icmp eq i8 %13, %6
  br i1 %14, label %15, label %7

15:                                               ; preds = %7, %10, %3
  %16 = phi ptr [ null, %3 ], [ %12, %10 ], [ null, %7 ]
  ret ptr %16
}

; Function Attrs: nofree norecurse nosync nounwind memory(argmem: read)
define hidden i32 @strlen(ptr nofree noundef readonly captures(none) %0) local_unnamed_addr #4 {
  br label %2

2:                                                ; preds = %2, %1
  %3 = phi i32 [ 0, %1 ], [ %7, %2 ]
  %4 = getelementptr inbounds nuw i8, ptr %0, i32 %3
  %5 = load i8, ptr %4, align 1, !tbaa !13
  %6 = icmp eq i8 %5, 0
  %7 = add i32 %3, 1
  br i1 %6, label %8, label %2, !llvm.loop !25

8:                                                ; preds = %2
  ret i32 %3
}

; Function Attrs: nofree norecurse nosync nounwind
define hidden ptr @realloc(ptr noundef %0, i32 noundef %1) local_unnamed_addr #0 {
  %3 = icmp eq ptr %0, null
  br i1 %3, label %4, label %6

4:                                                ; preds = %2
  %5 = tail call ptr @malloc(i32 noundef %1) #11
  br label %86

6:                                                ; preds = %2
  %7 = ptrtoint ptr %0 to i32
  %8 = load i32, ptr @begin, align 4, !tbaa !5
  %9 = icmp ne i32 %8, 0
  %10 = add nuw nsw i32 %8, 16
  %11 = icmp ule i32 %10, %7
  %12 = select i1 %9, i1 %11, i1 false
  %13 = load i32, ptr @end, align 4
  %14 = icmp ugt i32 %13, %7
  %15 = select i1 %12, i1 %14, i1 false
  %16 = and i32 %7, 15
  %17 = icmp eq i32 %16, 0
  %18 = and i1 %17, %15
  br i1 %18, label %19, label %32

19:                                               ; preds = %6
  %20 = add i32 %7, -16
  %21 = inttoptr i32 %20 to ptr
  %22 = load i32, ptr %21, align 4, !tbaa !8
  %23 = and i32 %22, 1
  %24 = icmp eq i32 %23, 0
  %25 = icmp ult i32 %22, 32
  %26 = or i1 %25, %24
  br i1 %26, label %32, label %27

27:                                               ; preds = %19
  %28 = and i32 %22, -16
  %29 = sub i32 %13, %20
  %30 = icmp ugt i32 %28, %29
  %31 = select i1 %30, ptr null, ptr %21
  br label %32

32:                                               ; preds = %6, %19, %27
  %33 = phi ptr [ null, %6 ], [ null, %19 ], [ %31, %27 ]
  %34 = icmp ugt i32 %1, 2147418080
  %35 = add nuw nsw i32 %1, 31
  %36 = and i32 %35, 2147483632
  %37 = tail call i32 @llvm.umax.i32(i32 %36, i32 32)
  %38 = icmp eq ptr %33, null
  %39 = or i1 %34, %38
  br i1 %39, label %86, label %40

40:                                               ; preds = %32
  %41 = load i32, ptr %33, align 4, !tbaa !8
  %42 = and i32 %41, -16
  %43 = icmp ugt i32 %37, %42
  br i1 %43, label %45, label %44

44:                                               ; preds = %40
  tail call fastcc void @use_span(ptr noundef %33, i32 noundef %37) #11
  br label %86

45:                                               ; preds = %40
  %46 = ptrtoint ptr %33 to i32
  %47 = add i32 %42, %46
  %48 = icmp ult i32 %47, %13
  br i1 %48, label %49, label %60

49:                                               ; preds = %45
  %50 = inttoptr i32 %47 to ptr
  %51 = load i32, ptr %50, align 4, !tbaa !8
  %52 = and i32 %51, 1
  %53 = icmp eq i32 %52, 0
  br i1 %53, label %54, label %60

54:                                               ; preds = %49
  %55 = and i32 %51, -16
  %56 = sub nsw i32 %37, %42
  %57 = icmp ult i32 %55, %56
  br i1 %57, label %60, label %58

58:                                               ; preds = %54
  %59 = tail call fastcc ptr @merge_next(ptr noundef nonnull %33) #11
  tail call fastcc void @use_span(ptr noundef %33, i32 noundef %37) #11
  br label %86

60:                                               ; preds = %54, %49, %45
  %61 = tail call ptr @malloc(i32 noundef %1) #11
  %62 = icmp eq ptr %61, null
  br i1 %62, label %86, label %63

63:                                               ; preds = %60
  %64 = add nsw i32 %42, -16
  %65 = icmp eq i32 %64, 0
  br i1 %65, label %85, label %66

66:                                               ; preds = %63, %66
  %67 = phi i32 [ %83, %66 ], [ 0, %63 ]
  %68 = getelementptr inbounds nuw i8, ptr %0, i32 %67
  %69 = load i8, ptr %68, align 1, !tbaa !13
  %70 = getelementptr inbounds nuw i8, ptr %61, i32 %67
  store i8 %69, ptr %70, align 1, !tbaa !13
  %71 = or disjoint i32 %67, 1
  %72 = getelementptr inbounds nuw i8, ptr %0, i32 %71
  %73 = load i8, ptr %72, align 1, !tbaa !13
  %74 = getelementptr inbounds nuw i8, ptr %61, i32 %71
  store i8 %73, ptr %74, align 1, !tbaa !13
  %75 = or disjoint i32 %67, 2
  %76 = getelementptr inbounds nuw i8, ptr %0, i32 %75
  %77 = load i8, ptr %76, align 1, !tbaa !13
  %78 = getelementptr inbounds nuw i8, ptr %61, i32 %75
  store i8 %77, ptr %78, align 1, !tbaa !13
  %79 = or disjoint i32 %67, 3
  %80 = getelementptr inbounds nuw i8, ptr %0, i32 %79
  %81 = load i8, ptr %80, align 1, !tbaa !13
  %82 = getelementptr inbounds nuw i8, ptr %61, i32 %79
  store i8 %81, ptr %82, align 1, !tbaa !13
  %83 = add nuw i32 %67, 4
  %84 = icmp eq i32 %83, %64
  br i1 %84, label %85, label %66, !llvm.loop !16

85:                                               ; preds = %66, %63
  tail call void @free(ptr noundef nonnull %0) #11
  br label %86

86:                                               ; preds = %32, %58, %60, %85, %44, %4
  %87 = phi ptr [ %5, %4 ], [ null, %32 ], [ %0, %44 ], [ %0, %58 ], [ %61, %85 ], [ null, %60 ]
  ret ptr %87
}

; Function Attrs: nofree norecurse nosync nounwind memory(argmem: read)
define hidden i32 @atoi(ptr nofree noundef readonly captures(none) %0) local_unnamed_addr #4 {
  %2 = load i8, ptr %0, align 1, !tbaa !13
  %3 = icmp eq i8 %2, 45
  %4 = icmp eq i8 %2, 43
  %5 = or i1 %3, %4
  %6 = zext i1 %5 to i32
  %7 = getelementptr inbounds nuw i8, ptr %0, i32 %6
  %8 = load i8, ptr %7, align 1, !tbaa !13
  %9 = add i8 %8, -48
  %10 = icmp ult i8 %9, 10
  br i1 %10, label %11, label %23

11:                                               ; preds = %1, %11
  %12 = phi i8 [ %20, %11 ], [ %8, %1 ]
  %13 = phi ptr [ %17, %11 ], [ %7, %1 ]
  %14 = phi i32 [ %19, %11 ], [ 0, %1 ]
  %15 = zext nneg i8 %12 to i32
  %16 = mul i32 %14, 10
  %17 = getelementptr inbounds nuw i8, ptr %13, i32 1
  %18 = add i32 %16, -48
  %19 = add i32 %18, %15
  %20 = load i8, ptr %17, align 1, !tbaa !13
  %21 = add i8 %20, -48
  %22 = icmp ult i8 %21, 10
  br i1 %22, label %11, label %23, !llvm.loop !26

23:                                               ; preds = %11, %1
  %24 = phi i32 [ 0, %1 ], [ %19, %11 ]
  %25 = sub i32 0, %24
  %26 = select i1 %3, i32 %25, i32 %24
  ret i32 %26
}

; Function Attrs: nofree norecurse nosync nounwind
define hidden ptr @carrot_alloc(i32 noundef %0) #5 {
  %2 = tail call ptr @malloc(i32 noundef %0) #11
  ret ptr %2
}

; Function Attrs: mustprogress nofree norecurse nosync nounwind willreturn memory(readwrite, inaccessiblemem: none, target_mem: none)
define hidden void @carrot_free(ptr noundef %0) #6 {
  tail call void @free(ptr noundef %0) #11
  ret void
}

; Function Attrs: mustprogress nocallback nofree nosync nounwind willreturn memory(read)
declare i32 @llvm.wasm.memory.size.i32(i32) #7

; Function Attrs: mustprogress nocallback nofree nosync nounwind willreturn
declare i32 @llvm.wasm.memory.grow.i32(i32, i32) #8

; Function Attrs: nocallback nocreateundeforpoison nofree nosync nounwind speculatable willreturn memory(none)
declare i32 @llvm.umax.i32(i32, i32) #9

; Function Attrs: nocallback nocreateundeforpoison nofree nosync nounwind speculatable willreturn memory(none)
declare i32 @llvm.umin.i32(i32, i32) #9

; Function Attrs: nocallback nofree nosync nounwind willreturn memory(inaccessiblemem: write)
declare void @llvm.assume(i1 noundef) #10

attributes #0 = { nofree norecurse nosync nounwind "no-builtins" "no-trapping-math"="true" "stack-protector-buffer-size"="8" "target-cpu"="generic" "target-features"="+bulk-memory,+bulk-memory-opt,+call-indirect-overlong,+multivalue,+mutable-globals,+nontrapping-fptoint,+reference-types,+sign-ext" }
attributes #1 = { mustprogress nofree norecurse nosync nounwind willreturn memory(readwrite, inaccessiblemem: none, target_mem: none) "no-builtins" "no-trapping-math"="true" "stack-protector-buffer-size"="8" "target-cpu"="generic" "target-features"="+bulk-memory,+bulk-memory-opt,+call-indirect-overlong,+multivalue,+mutable-globals,+nontrapping-fptoint,+reference-types,+sign-ext" }
attributes #2 = { nofree norecurse nosync nounwind memory(argmem: readwrite) "no-builtins" "no-trapping-math"="true" "stack-protector-buffer-size"="8" "target-cpu"="generic" "target-features"="+bulk-memory,+bulk-memory-opt,+call-indirect-overlong,+multivalue,+mutable-globals,+nontrapping-fptoint,+reference-types,+sign-ext" }
attributes #3 = { nofree norecurse nosync nounwind memory(argmem: write) "no-builtins" "no-trapping-math"="true" "stack-protector-buffer-size"="8" "target-cpu"="generic" "target-features"="+bulk-memory,+bulk-memory-opt,+call-indirect-overlong,+multivalue,+mutable-globals,+nontrapping-fptoint,+reference-types,+sign-ext" }
attributes #4 = { nofree norecurse nosync nounwind memory(argmem: read) "no-builtins" "no-trapping-math"="true" "stack-protector-buffer-size"="8" "target-cpu"="generic" "target-features"="+bulk-memory,+bulk-memory-opt,+call-indirect-overlong,+multivalue,+mutable-globals,+nontrapping-fptoint,+reference-types,+sign-ext" }
attributes #5 = { nofree norecurse nosync nounwind "no-builtins" "no-trapping-math"="true" "stack-protector-buffer-size"="8" "target-cpu"="generic" "target-features"="+bulk-memory,+bulk-memory-opt,+call-indirect-overlong,+multivalue,+mutable-globals,+nontrapping-fptoint,+reference-types,+sign-ext" "wasm-export-name"="carrot_alloc" }
attributes #6 = { mustprogress nofree norecurse nosync nounwind willreturn memory(readwrite, inaccessiblemem: none, target_mem: none) "no-builtins" "no-trapping-math"="true" "stack-protector-buffer-size"="8" "target-cpu"="generic" "target-features"="+bulk-memory,+bulk-memory-opt,+call-indirect-overlong,+multivalue,+mutable-globals,+nontrapping-fptoint,+reference-types,+sign-ext" "wasm-export-name"="carrot_free" }
attributes #7 = { mustprogress nocallback nofree nosync nounwind willreturn memory(read) }
attributes #8 = { mustprogress nocallback nofree nosync nounwind willreturn }
attributes #9 = { nocallback nocreateundeforpoison nofree nosync nounwind speculatable willreturn memory(none) }
attributes #10 = { nocallback nofree nosync nounwind willreturn memory(inaccessiblemem: write) }
attributes #11 = { nobuiltin "no-builtins" }

!llvm.errno.tbaa = !{!0}

!0 = !{!1, !2, i64 0}
!1 = !{!"__libc_errno", !2, i64 0}
!2 = !{!"int", !3, i64 0}
!3 = !{!"omnipotent char", !4, i64 0}
!4 = !{!"Simple C/C++ TBAA"}
!5 = !{!2, !2, i64 0}
!6 = !{!7, !2, i64 4}
!7 = !{!"", !2, i64 0, !2, i64 4, !2, i64 8, !2, i64 12}
!8 = !{!7, !2, i64 0}
!9 = !{!7, !2, i64 12}
!10 = !{!7, !2, i64 8}
!11 = distinct !{!11, !12}
!12 = !{!"llvm.loop.mustprogress"}
!13 = !{!3, !3, i64 0}
!14 = distinct !{!14, !15}
!15 = !{!"llvm.loop.unroll.disable"}
!16 = distinct !{!16, !12}
!17 = distinct !{!17, !15}
!18 = distinct !{!18, !12}
!19 = distinct !{!19, !12}
!20 = distinct !{!20, !15}
!21 = distinct !{!21, !15}
!22 = distinct !{!22, !12}
!23 = distinct !{!23, !12}
!24 = distinct !{!24, !12}
!25 = distinct !{!25, !12}
!26 = distinct !{!26, !12}
