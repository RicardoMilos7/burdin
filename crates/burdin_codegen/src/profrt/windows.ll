; Burdin CPU sampling profiler runtime for Windows.
; Spawns a background sampling thread that periodically suspends the target thread,
; reads its context, walks frame pointers, and resumes it (`spec/profile.md`, PF3).

declare ptr @getenv(ptr)
declare i32 @atoi(ptr)
declare ptr @calloc(i64, i64)
declare void @free(ptr)
declare ptr @fopen(ptr, ptr)
declare i64 @fwrite(ptr, i64, i64, ptr)
declare i32 @fclose(ptr)
declare i32 @GetCurrentProcessId()
declare i32 @GetCurrentThreadId()
declare ptr @CreateToolhelp32Snapshot(i32, i32)
declare i32 @Thread32First(ptr, ptr)
declare i32 @Thread32Next(ptr, ptr)
declare ptr @OpenThread(i32, i32, i32)
declare ptr @CreateThread(ptr, i64, ptr, ptr, i32, ptr)
declare void @Sleep(i32)
declare i32 @SuspendThread(ptr)
declare i32 @ResumeThread(ptr)
declare i32 @GetThreadContext(ptr, ptr)
declare i32 @WaitForSingleObject(ptr, i32)
declare i32 @CloseHandle(ptr)
declare ptr @burdin_rt_frame_info(ptr)
declare void @llvm.memset.p0.i64(ptr nocapture writeonly, i8, i64, i1 immarg)

@env_out = private unnamed_addr constant [23 x i8] c"BURDIN_CPU_PROFILE_OUT\00"
@env_freq = private unnamed_addr constant [24 x i8] c"BURDIN_CPU_PROFILE_FREQ\00"
@mode_wb = private unnamed_addr constant [3 x i8] c"wb\00"
@magic = private unnamed_addr constant [4 x i8] c"BPRF"

@prof_active = internal global i32 0, align 4
@prof_freq = internal global i32 999, align 4
@prof_count = internal global i64 0, align 8
@prof_buf = internal global ptr null, align 8
@prof_out_path = internal global ptr null, align 8
@prof_sampler_thread = internal global ptr null, align 8
@prof_pid = internal global i32 0, align 4

define internal void @burdin_rt_cpu_prof_w8(ptr %fp, i8 %v) {
  %a = alloca i8, align 1
  store i8 %v, ptr %a
  call i64 @fwrite(ptr %a, i64 1, i64 1, ptr %fp)
  ret void
}

define internal void @burdin_rt_cpu_prof_w32(ptr %fp, i32 %v) {
  %a = alloca i32, align 4
  store i32 %v, ptr %a
  call i64 @fwrite(ptr %a, i64 4, i64 1, ptr %fp)
  ret void
}

define internal void @burdin_rt_cpu_prof_w64(ptr %fp, i64 %v) {
  %a = alloca i64, align 8
  store i64 %v, ptr %a
  call i64 @fwrite(ptr %a, i64 8, i64 1, ptr %fp)
  ret void
}

define internal i32 @burdin_rt_cpu_prof_thread(ptr %arg) {
entry:
  %ctx = alloca [@CTX_SIZE@ x i8], align 16
  %te = alloca [28 x i8], align 4
  %my_tid = call i32 @GetCurrentThreadId()
  %my_pid = load i32, ptr @prof_pid, align 4
  %freq = load i32, ptr @prof_freq, align 4
  %ms0 = udiv i32 1000, %freq
  %ms_z = icmp eq i32 %ms0, 0
  %ms = select i1 %ms_z, i32 1, i32 %ms0
  br label %loop

loop:
  %act = load atomic i32, ptr @prof_active acquire, align 4
  %on = icmp ne i32 %act, 0
  br i1 %on, label %sample, label %exit

sample:
  call void @Sleep(i32 %ms)
  %act2 = load atomic i32, ptr @prof_active acquire, align 4
  %on2 = icmp ne i32 %act2, 0
  br i1 %on2, label %snap_threads, label %exit

snap_threads:
  ; TH32CS_SNAPTHREAD = 4
  %snap = call ptr @CreateToolhelp32Snapshot(i32 4, i32 0)
  %snap_bad = icmp eq ptr %snap, inttoptr (i64 -1 to ptr)
  br i1 %snap_bad, label %loop, label %first_thread

first_thread:
  store i32 28, ptr %te, align 4
  %has_first = call i32 @Thread32First(ptr %snap, ptr %te)
  %ok_first = icmp ne i32 %has_first, 0
  br i1 %ok_first, label %check_thread, label %close_snap

check_thread:
  %pid_p = getelementptr i8, ptr %te, i64 12
  %tpid = load i32, ptr %pid_p, align 4
  %same_pid = icmp eq i32 %tpid, %my_pid
  %tid_p = getelementptr i8, ptr %te, i64 8
  %ttid = load i32, ptr %tid_p, align 4
  %not_self = icmp ne i32 %ttid, %my_tid
  %want = and i1 %same_pid, %not_self
  br i1 %want, label %open_th, label %next_thread

open_th:
  ; THREAD_SUSPEND_RESUME (0x2) | THREAD_GET_CONTEXT (0x8) = 10
  %th = call ptr @OpenThread(i32 10, i32 0, i32 %ttid)
  %th_ok = icmp ne ptr %th, null
  br i1 %th_ok, label %do_suspend, label %next_thread

do_suspend:
  %sres = call i32 @SuspendThread(ptr %th)
  %sok = icmp ne i32 %sres, -1
  br i1 %sok, label %get_ctx, label %close_th

get_ctx:
  call void @llvm.memset.p0.i64(ptr %ctx, i8 0, i64 @CTX_SIZE@, i1 false)
  ; ContextFlags at offset 48 on AMD64, 0 on ARM64; setting both is harmless because 0..47 are P1..P6Home on AMD64.
  store i32 @CTX_FLAGS@, ptr %ctx, align 4
  %cf48 = getelementptr i8, ptr %ctx, i64 48
  store i32 @CTX_FLAGS@, ptr %cf48, align 4
  %gok = call i32 @GetThreadContext(ptr %th, ptr %ctx)
  %has_ctx = icmp ne i32 %gok, 0
  br i1 %has_ctx, label %record, label %resume

record:
  %idx = atomicrmw add ptr @prof_count, i64 1 monotonic, align 8
  %ok = icmp ult i64 %idx, 32768
  br i1 %ok, label %walk_init, label %resume

walk_init:
  %buf = load ptr, ptr @prof_buf, align 8
  %off = mul i64 %idx, 66
  %slot = getelementptr i64, ptr %buf, i64 %off
  %tid64 = zext i32 %ttid to i64
  store i64 %tid64, ptr %slot, align 8
  %depth_ptr = getelementptr i64, ptr %slot, i64 1
  %pc_p = getelementptr i8, ptr %ctx, i64 @PC_OFF@
  %pc0 = load i64, ptr %pc_p, align 8
  %fp_p = getelementptr i8, ptr %ctx, i64 @FP_OFF@
  %fp0 = load i64, ptr %fp_p, align 8
  %slot_pc0 = getelementptr i64, ptr %slot, i64 2
  store i64 %pc0, ptr %slot_pc0, align 8
  br label %walk

walk:
  %fp = phi i64 [ %fp0, %walk_init ], [ %next_fp, %walk_step ]
  %d = phi i64 [ 1, %walk_init ], [ %d_next, %walk_step ]
  %d_ok = icmp ult i64 %d, 64
  %fp_nz = icmp ne i64 %fp, 0
  %fp_low = and i64 %fp, 7
  %fp_al = icmp eq i64 %fp_low, 0
  %fp_hi = icmp ugt i64 %fp, 4096
  %c1 = and i1 %d_ok, %fp_nz
  %c2 = and i1 %fp_al, %fp_hi
  %cont = and i1 %c1, %c2
  br i1 %cont, label %walk_body, label %walk_done

walk_body:
  %fp_as_ptr = inttoptr i64 %fp to ptr
  %next_fp = load i64, ptr %fp_as_ptr, align 8
  %ret_addr_p = getelementptr i64, ptr %fp_as_ptr, i64 1
  %ret_pc = load i64, ptr %ret_addr_p, align 8
  %ret_nz = icmp ne i64 %ret_pc, 0
  br i1 %ret_nz, label %walk_store, label %walk_done

walk_store:
  %pc_idx = add i64 %d, 2
  %pc_slot = getelementptr i64, ptr %slot, i64 %pc_idx
  store i64 %ret_pc, ptr %pc_slot, align 8
  %d_next = add i64 %d, 1
  %mono = icmp ugt i64 %next_fp, %fp
  %diff = sub i64 %next_fp, %fp
  %small = icmp ult i64 %diff, 16777216
  %step_ok = and i1 %mono, %small
  br i1 %step_ok, label %walk_step, label %walk_done_store

walk_step:
  br label %walk

walk_done_store:
  store i64 %d_next, ptr %depth_ptr, align 8
  br label %resume

walk_done:
  store i64 %d, ptr %depth_ptr, align 8
  br label %resume

resume:
  call i32 @ResumeThread(ptr %th)
  br label %close_th

close_th:
  call i32 @CloseHandle(ptr %th)
  br label %next_thread

next_thread:
  store i32 28, ptr %te, align 4
  %has_next = call i32 @Thread32Next(ptr %snap, ptr %te)
  %ok_next = icmp ne i32 %has_next, 0
  br i1 %ok_next, label %check_thread, label %close_snap

close_snap:
  call i32 @CloseHandle(ptr %snap)
  br label %loop

exit:
  ret i32 0
}

define void @burdin_rt_cpu_prof_start() {
entry:
  %out = call ptr @getenv(ptr @env_out)
  %has_out = icmp ne ptr %out, null
  br i1 %has_out, label %check_empty, label %ret

check_empty:
  %c0 = load i8, ptr %out, align 1
  %ne = icmp ne i8 %c0, 0
  br i1 %ne, label %init, label %ret

init:
  store ptr %out, ptr @prof_out_path, align 8
  %fenv = call ptr @getenv(ptr @env_freq)
  %has_f = icmp ne ptr %fenv, null
  br i1 %has_f, label %parse_f, label %use_def_f

parse_f:
  %fv = call i32 @atoi(ptr %fenv)
  %f_lo = icmp sge i32 %fv, 1
  %f_hi = icmp sle i32 %fv, 100000
  %f_ok = and i1 %f_lo, %f_hi
  %f_clamped = select i1 %f_ok, i32 %fv, i32 999
  br label %set_f

use_def_f:
  br label %set_f

set_f:
  %freq = phi i32 [ %f_clamped, %parse_f ], [ 999, %use_def_f ]
  store i32 %freq, ptr @prof_freq, align 4
  %buf = call ptr @calloc(i64 32768, i64 528)
  store ptr %buf, ptr @prof_buf, align 8
  %buf_ok = icmp ne ptr %buf, null
  br i1 %buf_ok, label %spawn, label %ret

spawn:
  %pid = call i32 @GetCurrentProcessId()
  store i32 %pid, ptr @prof_pid, align 4
  store atomic i32 1, ptr @prof_active release, align 4
  %st = call ptr @CreateThread(ptr null, i64 0, ptr @burdin_rt_cpu_prof_thread, ptr null, i32 0, ptr null)
  store ptr %st, ptr @prof_sampler_thread, align 8
  br label %ret

ret:
  ret void
}

define void @burdin_rt_cpu_prof_stop() {
entry:
  %prev = atomicrmw xchg ptr @prof_active, i32 0 acq_rel, align 4
  %was_on = icmp ne i32 %prev, 0
  br i1 %was_on, label %join, label %done

join:
  %st = load ptr, ptr @prof_sampler_thread, align 8
  %has_st = icmp ne ptr %st, null
  br i1 %has_st, label %wait_st, label %open_file

wait_st:
  call i32 @WaitForSingleObject(ptr %st, i32 5000)
  call i32 @CloseHandle(ptr %st)
  br label %open_file

open_file:
  %path = load ptr, ptr @prof_out_path, align 8
  %fp = call ptr @fopen(ptr %path, ptr @mode_wb)
  %fp_ok = icmp ne ptr %fp, null
  br i1 %fp_ok, label %write_hdr, label %cleanup

write_hdr:
  call i64 @fwrite(ptr @magic, i64 1, i64 4, ptr %fp)
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 1)
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 3)
  %freq = load i32, ptr @prof_freq, align 4
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 %freq)
  %raw_cnt = load atomic i64, ptr @prof_count acquire, align 8
  %capped = icmp ugt i64 %raw_cnt, 32768
  %cnt = select i1 %capped, i64 32768, i64 %raw_cnt
  call void @burdin_rt_cpu_prof_w64(ptr %fp, i64 %cnt)
  %buf = load ptr, ptr @prof_buf, align 8
  br label %sample_loop

sample_loop:
  %i = phi i64 [ 0, %write_hdr ], [ %i_next, %sample_next ]
  %more = icmp ult i64 %i, %cnt
  br i1 %more, label %sample_body, label %close_file

sample_body:
  %off = mul i64 %i, 66
  %slot = getelementptr i64, ptr %buf, i64 %off
  %tid = load i64, ptr %slot, align 8
  %depth_p = getelementptr i64, ptr %slot, i64 1
  %depth64 = load i64, ptr %depth_p, align 8
  %depth32 = trunc i64 %depth64 to i32
  call void @burdin_rt_cpu_prof_w64(ptr %fp, i64 %tid)
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 %depth32)
  br label %frame_loop

frame_loop:
  %j = phi i64 [ 0, %sample_body ], [ %j_next, %frame_next ]
  %fmore = icmp ult i64 %j, %depth64
  br i1 %fmore, label %frame_body, label %sample_next

frame_body:
  %fidx = add i64 %j, 2
  %pc_p = getelementptr i64, ptr %slot, i64 %fidx
  %pc = load i64, ptr %pc_p, align 8
  call void @burdin_rt_cpu_prof_w64(ptr %fp, i64 %pc)
  %pc_ptr = inttoptr i64 %pc to ptr
  %fi = call ptr @burdin_rt_frame_info(ptr %pc_ptr)
  %has_fi = icmp ne ptr %fi, null
  br i1 %has_fi, label %write_sym, label %write_nosym

write_sym:
  call void @burdin_rt_cpu_prof_w8(ptr %fp, i8 1)
  %sym_addr = load i64, ptr %fi, align 8
  %name_pp = getelementptr i8, ptr %fi, i64 8
  %name_p = load ptr, ptr %name_pp, align 8
  %nlen_p = getelementptr i8, ptr %fi, i64 16
  %nlen64 = load i64, ptr %nlen_p, align 8
  %nlen32 = trunc i64 %nlen64 to i32
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 %nlen32)
  call i64 @fwrite(ptr %name_p, i64 1, i64 %nlen64, ptr %fp)

  %file_pp = getelementptr i8, ptr %fi, i64 24
  %file_p = load ptr, ptr %file_pp, align 8
  %flen_p = getelementptr i8, ptr %fi, i64 32
  %flen64 = load i64, ptr %flen_p, align 8
  %flen32 = trunc i64 %flen64 to i32
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 %flen32)
  %has_file = icmp ne i64 %flen64, 0
  br i1 %has_file, label %wfile, label %after_file

wfile:
  call i64 @fwrite(ptr %file_p, i64 1, i64 %flen64, ptr %fp)
  br label %after_file

after_file:
  %line_p = getelementptr i8, ptr %fi, i64 40
  %line = load i32, ptr %line_p, align 4
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 %line)
  %stop_p = getelementptr i8, ptr %fi, i64 44
  %stop = load i8, ptr %stop_p, align 1
  call void @burdin_rt_cpu_prof_w8(ptr %fp, i8 %stop)
  call void @burdin_rt_cpu_prof_w64(ptr %fp, i64 %sym_addr)
  br label %frame_next

write_nosym:
  call void @burdin_rt_cpu_prof_w8(ptr %fp, i8 0)
  br label %frame_next

frame_next:
  %j_next = add i64 %j, 1
  br label %frame_loop

sample_next:
  %i_next = add i64 %i, 1
  br label %sample_loop

close_file:
  call i32 @fclose(ptr %fp)
  br label %cleanup

cleanup:
  %b2 = load ptr, ptr @prof_buf, align 8
  call void @free(ptr %b2)
  store ptr null, ptr @prof_buf, align 8
  br label %done

done:
  ret void
}
