; Carrot CPU sampling profiler runtime for Windows.
; Spawns a high-priority background sampling thread paced with QPC + a high-resolution
; waitable timer, discovers process threads via NtGetNextThread (with Toolhelp32 fallback),
; skips idle threads via QueryThreadCycleTime, walks stacks with RtlLookupFunctionEntry +
; RtlVirtualUnwind, and bounds symbolization to the current executable image (`spec/profile.md`, PF3).

declare ptr @getenv(ptr)
declare i32 @atoi(ptr)
declare ptr @calloc(i64, i64)
declare void @free(ptr)
declare ptr @fopen(ptr, ptr)
declare i64 @fwrite(ptr, i64, i64, ptr)
declare i32 @fclose(ptr)
declare i32 @GetCurrentProcessId()
declare ptr @GetCurrentProcess()
declare i32 @GetCurrentThreadId()
declare ptr @GetCurrentThread()
declare i32 @GetThreadId(ptr)
declare ptr @GetModuleHandleA(ptr)
declare ptr @GetProcAddress(ptr, ptr)
declare i32 @SetThreadPriority(ptr, i32)
declare i32 @QueryPerformanceFrequency(ptr)
declare i32 @QueryPerformanceCounter(ptr)
declare i32 @QueryThreadCycleTime(ptr, ptr)
declare ptr @CreateEventW(ptr, i32, i32, ptr)
declare i32 @SetEvent(ptr)
declare ptr @CreateWaitableTimerExW(ptr, ptr, i32, i32)
declare i32 @SetWaitableTimer(ptr, ptr, i32, ptr, ptr, i32)
declare i32 @WaitForSingleObject(ptr, i32)
declare i32 @WaitForMultipleObjects(i32, ptr, i32, i32)
declare i32 @SwitchToThread()
declare ptr @CreateToolhelp32Snapshot(i32, i32)
declare i32 @Thread32First(ptr, ptr)
declare i32 @Thread32Next(ptr, ptr)
declare ptr @OpenThread(i32, i32, i32)
declare ptr @CreateThread(ptr, i64, ptr, ptr, i32, ptr)
declare i32 @SuspendThread(ptr)
declare i32 @ResumeThread(ptr)
declare i32 @GetThreadContext(ptr, ptr)
declare i32 @CloseHandle(ptr)
declare ptr @RtlLookupFunctionEntry(i64, ptr, ptr)
declare ptr @RtlVirtualUnwind(i32, i64, i64, ptr, ptr, ptr, ptr, ptr)
declare ptr @carrot_rt_frame_info(ptr)
declare void @llvm.memset.p0.i64(ptr nocapture writeonly, i8, i64, i1 immarg)

@env_out = private unnamed_addr constant [23 x i8] c"CARROT_CPU_PROFILE_OUT\00"
@env_freq = private unnamed_addr constant [24 x i8] c"CARROT_CPU_PROFILE_FREQ\00"
@mode_wb = private unnamed_addr constant [3 x i8] c"wb\00"
@magic = private unnamed_addr constant [4 x i8] c"BPRF"
@str_ntdll = private unnamed_addr constant [10 x i8] c"ntdll.dll\00"
@str_nt_get_next_thread = private unnamed_addr constant [16 x i8] c"NtGetNextThread\00"

@prof_active = internal global i32 0, align 4
@prof_freq = internal global i32 999, align 4
@prof_count = internal global i64 0, align 8
@prof_buf = internal global ptr null, align 8
@prof_out_path = internal global ptr null, align 8
@prof_sampler_thread = internal global ptr null, align 8
@prof_stop_event = internal global ptr null, align 8
@prof_pid = internal global i32 0, align 4
@prof_main_tid = internal global i32 0, align 4
@prof_self_base = internal global i64 0, align 8

define internal void @carrot_rt_cpu_prof_w8(ptr %fp, i8 %v) {
  %a = alloca i8, align 1
  store i8 %v, ptr %a
  call i64 @fwrite(ptr %a, i64 1, i64 1, ptr %fp)
  ret void
}

define internal void @carrot_rt_cpu_prof_w32(ptr %fp, i32 %v) {
  %a = alloca i32, align 4
  store i32 %v, ptr %a
  call i64 @fwrite(ptr %a, i64 4, i64 1, ptr %fp)
  ret void
}

define internal void @carrot_rt_cpu_prof_w64(ptr %fp, i64 %v) {
  %a = alloca i64, align 8
  store i64 %v, ptr %a
  call i64 @fwrite(ptr %a, i64 8, i64 1, ptr %fp)
  ret void
}

; Thread cache entry layout (24 bytes):
;   offset 0:  i32 tid
;   offset 4:  i32 seen
;   offset 8:  ptr handle
;   offset 16: i64 last_cycles
; Capacity: 256 threads.

; Adds or marks-seen one thread `(ttid, opt_handle)` in `table`.
; If `opt_handle` is non-null, ownership of `opt_handle` is taken when inserted and closed if already present.
define internal void @carrot_rt_cpu_prof_track_thread(ptr %table, ptr %count_p, i32 %ttid, ptr %opt_handle) {
entry:
  %cyc = alloca i64, align 8
  %cur_cnt = load i32, ptr %count_p, align 4
  br label %find_loop

find_loop:
  %fi = phi i32 [ 0, %entry ], [ %fi_next, %find_next ]
  %fmore = icmp ult i32 %fi, %cur_cnt
  br i1 %fmore, label %find_body, label %not_found

find_body:
  %fi64 = zext i32 %fi to i64
  %foff = mul i64 %fi64, 24
  %fent = getelementptr i8, ptr %table, i64 %foff
  %ftid = load i32, ptr %fent, align 4
  %match = icmp eq i32 %ftid, %ttid
  br i1 %match, label %mark_seen, label %find_next

mark_seen:
  %fseen_p = getelementptr i8, ptr %fent, i64 4
  store i32 1, ptr %fseen_p, align 4
  %has_dup = icmp ne ptr %opt_handle, null
  br i1 %has_dup, label %close_dup, label %ret

close_dup:
  call i32 @CloseHandle(ptr %opt_handle)
  br label %ret

find_next:
  %fi_next = add i32 %fi, 1
  br label %find_loop

not_found:
  %has_room = icmp ult i32 %cur_cnt, 256
  br i1 %has_room, label %get_handle, label %drop_extra

drop_extra:
  %has_ex = icmp ne ptr %opt_handle, null
  br i1 %has_ex, label %close_ex, label %ret

close_ex:
  call i32 @CloseHandle(ptr %opt_handle)
  br label %ret

get_handle:
  %have_h = icmp ne ptr %opt_handle, null
  br i1 %have_h, label %init_new, label %open_new

open_new:
  ; THREAD_SUSPEND_RESUME (0x2) | THREAD_GET_CONTEXT (0x8) | THREAD_QUERY_LIMITED_INFORMATION (0x800) = 2058
  %opened = call ptr @OpenThread(i32 2058, i32 0, i32 %ttid)
  %open_ok = icmp ne ptr %opened, null
  br i1 %open_ok, label %init_new, label %ret

init_new:
  %th = phi ptr [ %opt_handle, %get_handle ], [ %opened, %open_new ]
  store i64 0, ptr %cyc, align 8
  call i32 @QueryThreadCycleTime(ptr %th, ptr %cyc)
  %c_init = load i64, ptr %cyc, align 8
  %nc64 = zext i32 %cur_cnt to i64
  %noff = mul i64 %nc64, 24
  %nent = getelementptr i8, ptr %table, i64 %noff
  store i32 %ttid, ptr %nent, align 4
  %nseen_p = getelementptr i8, ptr %nent, i64 4
  store i32 1, ptr %nseen_p, align 4
  %nh_p = getelementptr i8, ptr %nent, i64 8
  store ptr %th, ptr %nh_p, align 8
  %ncyc_p = getelementptr i8, ptr %nent, i64 16
  store i64 %c_init, ptr %ncyc_p, align 8
  %new_cnt = add i32 %cur_cnt, 1
  store i32 %new_cnt, ptr %count_p, align 4
  br label %ret

ret:
  ret void
}

; Refreshes the cached thread list for the current process.
; Uses NtGetNextThread (~0.02 ms, current process only) when available, falling back to
; CreateToolhelp32Snapshot if NtGetNextThread cannot be resolved.
define internal void @carrot_rt_cpu_prof_refresh_threads(ptr %table, ptr %count_p, i32 %my_pid, i32 %my_tid, ptr %nt_get_next) {
entry:
  %te = alloca [28 x i8], align 4
  %next_h_p = alloca ptr, align 8
  %cnt0 = load i32, ptr %count_p, align 4
  br label %clear_seen

clear_seen:
  %ci = phi i32 [ 0, %entry ], [ %ci_next, %clear_body ]
  %cmore = icmp ult i32 %ci, %cnt0
  br i1 %cmore, label %clear_body, label %choose_enum

clear_body:
  %ci64 = zext i32 %ci to i64
  %coff = mul i64 %ci64, 24
  %cseen_p = getelementptr i8, ptr %table, i64 %coff
  %cseen_f = getelementptr i8, ptr %cseen_p, i64 4
  store i32 0, ptr %cseen_f, align 4
  %ci_next = add i32 %ci, 1
  br label %clear_seen

choose_enum:
  %has_nt = icmp ne ptr %nt_get_next, null
  br i1 %has_nt, label %nt_init, label %take_snap

nt_init:
  %proc_h = call ptr @GetCurrentProcess()
  br label %nt_loop

nt_loop:
  %cur_h = phi ptr [ null, %nt_init ], [ %next_h, %nt_step ]
  store ptr null, ptr %next_h_p, align 8
  ; THREAD_SUSPEND_RESUME (0x2) | THREAD_GET_CONTEXT (0x8) | THREAD_QUERY_LIMITED_INFORMATION (0x800) = 2058
  %st = call i32 %nt_get_next(ptr %proc_h, ptr %cur_h, i32 2058, i32 0, i32 0, ptr %next_h_p)
  %had_cur = icmp ne ptr %cur_h, null
  br i1 %had_cur, label %nt_close_cur, label %nt_check

nt_close_cur:
  call i32 @CloseHandle(ptr %cur_h)
  br label %nt_check

nt_check:
  %st_ok = icmp sge i32 %st, 0
  %next_h = load ptr, ptr %next_h_p, align 8
  %h_ok = icmp ne ptr %next_h, null
  %nt_more = and i1 %st_ok, %h_ok
  br i1 %nt_more, label %nt_body, label %compact_start

nt_body:
  %ntid = call i32 @GetThreadId(ptr %next_h)
  %nt_nz = icmp ne i32 %ntid, 0
  %nt_not_self = icmp ne i32 %ntid, %my_tid
  %nt_want = and i1 %nt_nz, %nt_not_self
  br i1 %nt_want, label %nt_track, label %nt_step

nt_track:
  ; Pass null as opt_handle so track_thread opens its own cached handle while we keep %next_h for NtGetNextThread iteration.
  call void @carrot_rt_cpu_prof_track_thread(ptr %table, ptr %count_p, i32 %ntid, ptr null)
  br label %nt_step

nt_step:
  br label %nt_loop

take_snap:
  ; TH32CS_SNAPTHREAD = 4
  %snap = call ptr @CreateToolhelp32Snapshot(i32 4, i32 0)
  %snap_bad = icmp eq ptr %snap, inttoptr (i64 -1 to ptr)
  br i1 %snap_bad, label %done, label %first_th

first_th:
  store i32 28, ptr %te, align 4
  %has_first = call i32 @Thread32First(ptr %snap, ptr %te)
  %ok_first = icmp ne i32 %has_first, 0
  br i1 %ok_first, label %check_th, label %close_snap

check_th:
  %pid_p = getelementptr i8, ptr %te, i64 12
  %tpid = load i32, ptr %pid_p, align 4
  %same_pid = icmp eq i32 %tpid, %my_pid
  %tid_p = getelementptr i8, ptr %te, i64 8
  %ttid = load i32, ptr %tid_p, align 4
  %not_self = icmp ne i32 %ttid, %my_tid
  %want = and i1 %same_pid, %not_self
  br i1 %want, label %snap_track, label %next_th

snap_track:
  call void @carrot_rt_cpu_prof_track_thread(ptr %table, ptr %count_p, i32 %ttid, ptr null)
  br label %next_th

next_th:
  store i32 28, ptr %te, align 4
  %has_next = call i32 @Thread32Next(ptr %snap, ptr %te)
  %ok_next = icmp ne i32 %has_next, 0
  br i1 %ok_next, label %check_th, label %close_snap

close_snap:
  call i32 @CloseHandle(ptr %snap)
  br label %compact_start

compact_start:
  %tot = load i32, ptr %count_p, align 4
  br label %compact_loop

compact_loop:
  %r = phi i32 [ 0, %compact_start ], [ %r_next, %compact_step ]
  %w = phi i32 [ 0, %compact_start ], [ %w_next, %compact_step ]
  %rmore = icmp ult i32 %r, %tot
  br i1 %rmore, label %compact_body, label %compact_done

compact_body:
  %r64 = zext i32 %r to i64
  %roff = mul i64 %r64, 24
  %rent = getelementptr i8, ptr %table, i64 %roff
  %rseen_p = getelementptr i8, ptr %rent, i64 4
  %rseen = load i32, ptr %rseen_p, align 4
  %alive = icmp ne i32 %rseen, 0
  br i1 %alive, label %keep_entry, label %drop_entry

keep_entry:
  %diff_rw = icmp ne i32 %r, %w
  br i1 %diff_rw, label %copy_entry, label %keep_done

copy_entry:
  %w64 = zext i32 %w to i64
  %woff = mul i64 %w64, 24
  %went = getelementptr i8, ptr %table, i64 %woff
  %v0 = load i64, ptr %rent, align 8
  store i64 %v0, ptr %went, align 8
  %rp1 = getelementptr i8, ptr %rent, i64 8
  %wp1 = getelementptr i8, ptr %went, i64 8
  %v1 = load i64, ptr %rp1, align 8
  store i64 %v1, ptr %wp1, align 8
  %rp2 = getelementptr i8, ptr %rent, i64 16
  %wp2 = getelementptr i8, ptr %went, i64 16
  %v2 = load i64, ptr %rp2, align 8
  store i64 %v2, ptr %wp2, align 8
  br label %keep_done

keep_done:
  %w_inc = add i32 %w, 1
  br label %compact_step

drop_entry:
  %rh_p = getelementptr i8, ptr %rent, i64 8
  %rh = load ptr, ptr %rh_p, align 8
  call i32 @CloseHandle(ptr %rh)
  br label %compact_step

compact_step:
  %w_next = phi i32 [ %w_inc, %keep_done ], [ %w, %drop_entry ]
  %r_next = add i32 %r, 1
  br label %compact_loop

compact_done:
  store i32 %w, ptr %count_p, align 4
  br label %done

done:
  ret void
}

; Suspends one thread, captures its CONTEXT (which also synchronizes the suspend barrier so
; KTHREAD.CycleTime is flushed), skips idle/waiting threads whose CPU cycle count did not
; advance since the last sample, and walks up to 64 frames with RtlLookupFunctionEntry +
; RtlVirtualUnwind.
define internal void @carrot_rt_cpu_prof_sample_one(ptr %th, i32 %ttid, ptr %prev_cyc_p, ptr %ctx) {
entry:
  %img_base = alloca i64, align 8
  %handler_data = alloca ptr, align 8
  %establisher = alloca i64, align 8
  %cyc_p = alloca i64, align 8

  %sres = call i32 @SuspendThread(ptr %th)
  %sok = icmp ne i32 %sres, -1
  br i1 %sok, label %get_ctx, label %ret

get_ctx:
  call void @llvm.memset.p0.i64(ptr %ctx, i8 0, i64 @CTX_SIZE@, i1 false)
  %cf_p = getelementptr i8, ptr %ctx, i64 @CTX_FLAGS_OFF@
  store i32 @CTX_FLAGS@, ptr %cf_p, align 4
  %gok = call i32 @GetThreadContext(ptr %th, ptr %ctx)
  %has_ctx = icmp ne i32 %gok, 0
  br i1 %has_ctx, label %check_cycles, label %resume

check_cycles:
  store i64 0, ptr %cyc_p, align 8
  %qok = call i32 @QueryThreadCycleTime(ptr %th, ptr %cyc_p)
  %q_good = icmp ne i32 %qok, 0
  br i1 %q_good, label %cmp_cycles, label %claim

cmp_cycles:
  %cur_cyc = load i64, ptr %cyc_p, align 8
  %prev_cyc = load i64, ptr %prev_cyc_p, align 8
  ; Always update prev_cyc so SuspendThread+GetThreadContext APC overhead (~15-35k cycles on
  ; an idle thread) cannot accumulate across ticks into a false sample.
  store i64 %cur_cyc, ptr %prev_cyc_p, align 8
  %cyc_gt = icmp ugt i64 %cur_cyc, %prev_cyc
  %cyc_delta = sub i64 %cur_cyc, %prev_cyc
  ; Require >= 80,000 cycles (~25 us at 3 GHz) to distinguish real CPU execution from the
  ; kernel suspend-APC overhead of sampling a blocked/waiting thread.
  %cyc_real = icmp uge i64 %cyc_delta, 80000
  %ran = and i1 %cyc_gt, %cyc_real
  br i1 %ran, label %claim, label %resume

claim:
  %idx = atomicrmw add ptr @prof_count, i64 1 monotonic, align 8
  %ok = icmp ult i64 %idx, 65536
  br i1 %ok, label %walk_init, label %resume

walk_init:
  %buf = load ptr, ptr @prof_buf, align 8
  %off = mul i64 %idx, 66
  %slot = getelementptr i64, ptr %buf, i64 %off
  %tid64 = zext i32 %ttid to i64
  store i64 %tid64, ptr %slot, align 8
  %depth_ptr = getelementptr i64, ptr %slot, i64 1
  store i64 0, ptr %depth_ptr, align 8
  %pc_p = getelementptr i8, ptr %ctx, i64 @PC_OFF@
  %sp_p = getelementptr i8, ptr %ctx, i64 @SP_OFF@
  br label %walk

walk:
  %d = phi i64 [ 0, %walk_init ], [ %d_next, %walk_continue ]
  %pc = load i64, ptr %pc_p, align 8
  %sp = load i64, ptr %sp_p, align 8
  %pc_ok = icmp ugt i64 %pc, 4096
  br i1 %pc_ok, label %store_pc, label %walk_done

store_pc:
  %pc_idx = add i64 %d, 2
  %pc_slot = getelementptr i64, ptr %slot, i64 %pc_idx
  store i64 %pc, ptr %pc_slot, align 8
  %d_next = add i64 %d, 1
  %d_more = icmp ult i64 %d_next, 64
  br i1 %d_more, label %unwind_step, label %walk_done_next

unwind_step:
  ; For caller frames (d > 0), subtract 1 from the return address so lookup hits the call site.
  %is_first = icmp eq i64 %d, 0
  %pc_minus_1 = sub i64 %pc, 1
  %lookup_pc = select i1 %is_first, i64 %pc, i64 %pc_minus_1
  store i64 0, ptr %img_base, align 8
  %rf = call ptr @RtlLookupFunctionEntry(i64 %lookup_pc, ptr %img_base, ptr null)
  %has_rf = icmp ne ptr %rf, null
  br i1 %has_rf, label %virtual_unwind, label %leaf_unwind

virtual_unwind:
  %base = load i64, ptr %img_base, align 8
  store ptr null, ptr %handler_data, align 8
  store i64 0, ptr %establisher, align 8
  call ptr @RtlVirtualUnwind(i32 0, i64 %base, i64 %lookup_pc, ptr %rf, ptr %ctx, ptr %handler_data, ptr %establisher, ptr null)
  %new_pc = load i64, ptr %pc_p, align 8
  %new_sp = load i64, ptr %sp_p, align 8
  %npc_ok = icmp ugt i64 %new_pc, 4096
  %same_pc = icmp eq i64 %new_pc, %pc
  %same_sp = icmp eq i64 %new_sp, %sp
  %stuck = and i1 %same_pc, %same_sp
  %not_stuck = xor i1 %stuck, true
  %sp_mono = icmp uge i64 %new_sp, %sp
  %p1 = and i1 %npc_ok, %not_stuck
  %p2 = and i1 %p1, %sp_mono
  br i1 %p2, label %walk_continue, label %walk_done_next

leaf_unwind:
  %arm64 = icmp ne i32 @IS_ARM64@, 0
  br i1 %arm64, label %leaf_arm64, label %leaf_amd64

leaf_amd64:
  %sp_hi = icmp ugt i64 %sp, 4096
  %sp_low = and i64 %sp, 7
  %sp_al = icmp eq i64 %sp_low, 0
  %sp_valid = and i1 %sp_hi, %sp_al
  br i1 %sp_valid, label %leaf_amd64_pop, label %walk_done_next

leaf_amd64_pop:
  %sp_ptr = inttoptr i64 %sp to ptr
  %ret_pc = load i64, ptr %sp_ptr, align 8
  %pop_sp = add i64 %sp, 8
  store i64 %ret_pc, ptr %pc_p, align 8
  store i64 %pop_sp, ptr %sp_p, align 8
  %rpc_ok = icmp ugt i64 %ret_pc, 4096
  br i1 %rpc_ok, label %walk_continue, label %walk_done_next

leaf_arm64:
  %lr_p = getelementptr i8, ptr %ctx, i64 @LR_OFF@
  %lr = load i64, ptr %lr_p, align 8
  %lr_hi = icmp ugt i64 %lr, 4096
  %lr_diff = icmp ne i64 %lr, %pc
  %lr_ok = and i1 %lr_hi, %lr_diff
  br i1 %lr_ok, label %leaf_arm64_set, label %walk_done_next

leaf_arm64_set:
  store i64 %lr, ptr %pc_p, align 8
  store i64 0, ptr %lr_p, align 8
  br label %walk_continue

walk_continue:
  br label %walk

walk_done_next:
  store i64 %d_next, ptr %depth_ptr, align 8
  br label %resume

walk_done:
  store i64 %d, ptr %depth_ptr, align 8
  br label %resume

resume:
  call i32 @ResumeThread(ptr %th)
  br label %ret

ret:
  ret void
}

define internal i32 @carrot_rt_cpu_prof_thread(ptr %arg) {
entry:
  %ctx = alloca [@CTX_SIZE@ x i8], align 16
  %table = alloca [6144 x i8], align 8
  %count_p = alloca i32, align 4
  %qpf_p = alloca i64, align 8
  %now_p = alloca i64, align 8
  %due_p = alloca i64, align 8
  %cyc_p = alloca i64, align 8
  %handles = alloca [2 x ptr], align 8

  store i32 0, ptr %count_p, align 4
  ; Boost sampler thread priority so 100%-busy worker threads do not starve it.
  ; THREAD_PRIORITY_HIGHEST = 2
  %self_th = call ptr @GetCurrentThread()
  call i32 @SetThreadPriority(ptr %self_th, i32 2)

  %my_tid = call i32 @GetCurrentThreadId()
  %my_pid = load i32, ptr @prof_pid, align 4
  %freq32 = load i32, ptr @prof_freq, align 4
  %freq64 = zext i32 %freq32 to i64

  ; Resolve ntdll!NtGetNextThread for O(process threads) thread enumeration (~20 us).
  %ntdll = call ptr @GetModuleHandleA(ptr @str_ntdll)
  %has_ntdll = icmp ne ptr %ntdll, null
  br i1 %has_ntdll, label %resolve_nt, label %no_nt

resolve_nt:
  %nt_fn = call ptr @GetProcAddress(ptr %ntdll, ptr @str_nt_get_next_thread)
  br label %have_nt

no_nt:
  br label %have_nt

have_nt:
  %nt_get_next = phi ptr [ %nt_fn, %resolve_nt ], [ null, %no_nt ]

  store i64 10000000, ptr %qpf_p, align 8
  call i32 @QueryPerformanceFrequency(ptr %qpf_p)
  %qpf_raw = load i64, ptr %qpf_p, align 8
  %qpf_z = icmp sle i64 %qpf_raw, 0
  %qpf = select i1 %qpf_z, i64 10000000, i64 %qpf_raw

  %per0 = sdiv i64 %qpf, %freq64
  %per_z = icmp sle i64 %per0, 0
  %period = select i1 %per_z, i64 1, i64 %per0

  ; With NtGetNextThread (~20 us), refresh every 10 ms; with Toolhelp32 fallback, every 200 ms.
  %fast_enum = icmp ne ptr %nt_get_next, null
  %ref_div = select i1 %fast_enum, i64 100, i64 5
  %ref0 = sdiv i64 %qpf, %ref_div
  %ref_z = icmp sle i64 %ref0, 0
  %refresh_period = select i1 %ref_z, i64 1, i64 %ref0
  %init_div = select i1 %fast_enum, i64 250, i64 20
  %init_ref0 = sdiv i64 %qpf, %init_div
  %init_ref_z = icmp sle i64 %init_ref0, 0
  %init_refresh = select i1 %init_ref_z, i64 1, i64 %init_ref0

  ; Create high-resolution waitable timer (CREATE_WAITABLE_TIMER_HIGH_RESOLUTION = 2, TIMER_ALL_ACCESS = 0x1F0003 = 2031619).
  %t_hi = call ptr @CreateWaitableTimerExW(ptr null, ptr null, i32 2, i32 2031619)
  %t_hi_ok = icmp ne ptr %t_hi, null
  br i1 %t_hi_ok, label %have_timer, label %fallback_timer

fallback_timer:
  %t_lo = call ptr @CreateWaitableTimerExW(ptr null, ptr null, i32 0, i32 2031619)
  br label %have_timer

have_timer:
  %timer = phi ptr [ %t_hi, %have_nt ], [ %t_lo, %fallback_timer ]
  %stop_ev = load ptr, ptr @prof_stop_event, align 8
  store ptr %stop_ev, ptr %handles, align 8
  %h1_p = getelementptr ptr, ptr %handles, i64 1
  store ptr %timer, ptr %h1_p, align 8

  ; Immediately track the main thread so tick #1 samples it with zero discovery delay.
  %main_tid = load i32, ptr @prof_main_tid, align 4
  %main_ok_id = icmp ne i32 %main_tid, 0
  br i1 %main_ok_id, label %open_main, label %init_clock

open_main:
  %mth = call ptr @OpenThread(i32 2058, i32 0, i32 %main_tid)
  %mth_ok = icmp ne ptr %mth, null
  br i1 %mth_ok, label %add_main, label %init_clock

add_main:
  store i64 0, ptr %cyc_p, align 8
  call i32 @QueryThreadCycleTime(ptr %mth, ptr %cyc_p)
  %mcyc = load i64, ptr %cyc_p, align 8
  store i32 %main_tid, ptr %table, align 4
  %ms_p = getelementptr i8, ptr %table, i64 4
  store i32 1, ptr %ms_p, align 4
  %mh_p = getelementptr i8, ptr %table, i64 8
  store ptr %mth, ptr %mh_p, align 8
  %mc_p = getelementptr i8, ptr %table, i64 16
  store i64 %mcyc, ptr %mc_p, align 8
  store i32 1, ptr %count_p, align 4
  br label %init_clock

init_clock:
  store i64 0, ptr %now_p, align 8
  call i32 @QueryPerformanceCounter(ptr %now_p)
  %t0 = load i64, ptr %now_p, align 8
  %dl0 = add i64 %t0, %period
  %rf0 = add i64 %t0, %init_refresh
  br label %loop

loop:
  %deadline = phi i64 [ %dl0, %init_clock ], [ %next_dl, %after_sample ]
  %next_ref = phi i64 [ %rf0, %init_clock ], [ %next_ref_out, %after_sample ]
  %act = load atomic i32, ptr @prof_active acquire, align 4
  %on = icmp ne i32 %act, 0
  br i1 %on, label %wait_check, label %cleanup

wait_check:
  call i32 @QueryPerformanceCounter(ptr %now_p)
  %now0 = load i64, ptr %now_p, align 8
  %need_wait = icmp slt i64 %now0, %deadline
  br i1 %need_wait, label %compute_wait, label %tick

compute_wait:
  %rem_ticks = sub i64 %deadline, %now0
  ; Convert remaining QPC ticks to 100ns units: (rem_ticks * 10_000_000) / qpf
  %rem_scaled = mul i64 %rem_ticks, 10000000
  %rem_100ns = sdiv i64 %rem_scaled, %qpf
  %can_timer = icmp ne ptr %timer, null
  %has_ev = icmp ne ptr %stop_ev, null
  ; Use the high-res waitable timer when >= 1.0 ms remains (sleeping rem - 0.5 ms so we wake
  ; right before the deadline and finish the tail with SwitchToThread without overshooting).
  %long_enough = icmp sge i64 %rem_100ns, 10000
  %u1 = and i1 %can_timer, %has_ev
  %use_timer = and i1 %u1, %long_enough
  br i1 %use_timer, label %do_timer_wait, label %spin_wait

do_timer_wait:
  %sleep_100ns = sub i64 %rem_100ns, 5000
  %neg_due = sub i64 0, %sleep_100ns
  store i64 %neg_due, ptr %due_p, align 8
  call i32 @SetWaitableTimer(ptr %timer, ptr %due_p, i32 0, ptr null, ptr null, i32 0)
  ; INFINITE = -1
  call i32 @WaitForMultipleObjects(i32 2, ptr %handles, i32 0, i32 -1)
  %act_w = load atomic i32, ptr @prof_active acquire, align 4
  %on_w = icmp ne i32 %act_w, 0
  br i1 %on_w, label %spin_check, label %cleanup

spin_check:
  call i32 @QueryPerformanceCounter(ptr %now_p)
  %now_w = load i64, ptr %now_p, align 8
  %rem_after = icmp slt i64 %now_w, %deadline
  br i1 %rem_after, label %spin_wait, label %tick

spin_wait:
  %act_s = load atomic i32, ptr @prof_active acquire, align 4
  %on_s = icmp ne i32 %act_s, 0
  br i1 %on_s, label %spin_step, label %cleanup

spin_step:
  call i32 @SwitchToThread()
  call i32 @QueryPerformanceCounter(ptr %now_p)
  %now_s = load i64, ptr %now_p, align 8
  %still_wait = icmp slt i64 %now_s, %deadline
  br i1 %still_wait, label %spin_wait, label %after_wait

after_wait:
  %act2 = load atomic i32, ptr @prof_active acquire, align 4
  %on2 = icmp ne i32 %act2, 0
  br i1 %on2, label %tick, label %cleanup

tick:
  call i32 @QueryPerformanceCounter(ptr %now_p)
  %now1 = load i64, ptr %now_p, align 8
  %dl_adv = add i64 %deadline, %period
  %fell_behind = icmp slt i64 %dl_adv, %now1
  %dl_reset = add i64 %now1, %period
  %next_dl = select i1 %fell_behind, i64 %dl_reset, i64 %dl_adv

  %do_ref = icmp sge i64 %now1, %next_ref
  br i1 %do_ref, label %run_refresh, label %sample_all

run_refresh:
  call void @carrot_rt_cpu_prof_refresh_threads(ptr %table, ptr %count_p, i32 %my_pid, i32 %my_tid, ptr %nt_get_next)
  call i32 @QueryPerformanceCounter(ptr %now_p)
  %now_after_ref = load i64, ptr %now_p, align 8
  %ref_adv = add i64 %now_after_ref, %refresh_period
  br label %sample_all

sample_all:
  %next_ref_out = phi i64 [ %next_ref, %tick ], [ %ref_adv, %run_refresh ]
  %tcnt = load i32, ptr %count_p, align 4
  br label %th_loop

th_loop:
  %ti = phi i32 [ 0, %sample_all ], [ %ti_next, %th_next ]
  %tmore = icmp ult i32 %ti, %tcnt
  br i1 %tmore, label %th_body, label %after_sample

th_body:
  %ti64 = zext i32 %ti to i64
  %toff = mul i64 %ti64, 24
  %tent = getelementptr i8, ptr %table, i64 %toff
  %ttid = load i32, ptr %tent, align 4
  %th_p = getelementptr i8, ptr %tent, i64 8
  %th = load ptr, ptr %th_p, align 8
  %prev_p = getelementptr i8, ptr %tent, i64 16
  call void @carrot_rt_cpu_prof_sample_one(ptr %th, i32 %ttid, ptr %prev_p, ptr %ctx)
  br label %th_next

th_next:
  %ti_next = add i32 %ti, 1
  br label %th_loop

after_sample:
  br label %loop

cleanup:
  %fcnt = load i32, ptr %count_p, align 4
  br label %close_loop

close_loop:
  %ki = phi i32 [ 0, %cleanup ], [ %ki_next, %close_body ]
  %kmore = icmp ult i32 %ki, %fcnt
  br i1 %kmore, label %close_body, label %close_timer

close_body:
  %ki64 = zext i32 %ki to i64
  %koff = mul i64 %ki64, 24
  %kent = getelementptr i8, ptr %table, i64 %koff
  %kh_p = getelementptr i8, ptr %kent, i64 8
  %kh = load ptr, ptr %kh_p, align 8
  call i32 @CloseHandle(ptr %kh)
  %ki_next = add i32 %ki, 1
  br label %close_loop

close_timer:
  %has_t = icmp ne ptr %timer, null
  br i1 %has_t, label %do_close_timer, label %exit

do_close_timer:
  call i32 @CloseHandle(ptr %timer)
  br label %exit

exit:
  ret i32 0
}

define void @carrot_rt_cpu_prof_start() {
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
  %buf = call ptr @calloc(i64 65536, i64 528)
  store ptr %buf, ptr @prof_buf, align 8
  %buf_ok = icmp ne ptr %buf, null
  br i1 %buf_ok, label %spawn, label %ret

spawn:
  %pid = call i32 @GetCurrentProcessId()
  store i32 %pid, ptr @prof_pid, align 4
  %mtid = call i32 @GetCurrentThreadId()
  store i32 %mtid, ptr @prof_main_tid, align 4
  %mod = call ptr @GetModuleHandleA(ptr null)
  %mod_i = ptrtoint ptr %mod to i64
  store i64 %mod_i, ptr @prof_self_base, align 8
  %ev = call ptr @CreateEventW(ptr null, i32 1, i32 0, ptr null)
  store ptr %ev, ptr @prof_stop_event, align 8
  store atomic i32 1, ptr @prof_active release, align 4
  %st = call ptr @CreateThread(ptr null, i64 0, ptr @carrot_rt_cpu_prof_thread, ptr null, i32 0, ptr null)
  store ptr %st, ptr @prof_sampler_thread, align 8
  br label %ret

ret:
  ret void
}

define void @carrot_rt_cpu_prof_stop() {
entry:
  %img_base = alloca i64, align 8
  %prev = atomicrmw xchg ptr @prof_active, i32 0 acq_rel, align 4
  %was_on = icmp ne i32 %prev, 0
  br i1 %was_on, label %signal_stop, label %done

signal_stop:
  %ev = load ptr, ptr @prof_stop_event, align 8
  %has_ev = icmp ne ptr %ev, null
  br i1 %has_ev, label %do_signal, label %join

do_signal:
  call i32 @SetEvent(ptr %ev)
  br label %join

join:
  %st = load ptr, ptr @prof_sampler_thread, align 8
  %has_st = icmp ne ptr %st, null
  br i1 %has_st, label %wait_st, label %close_ev

wait_st:
  call i32 @WaitForSingleObject(ptr %st, i32 5000)
  call i32 @CloseHandle(ptr %st)
  store ptr null, ptr @prof_sampler_thread, align 8
  br label %close_ev

close_ev:
  %ev2 = load ptr, ptr @prof_stop_event, align 8
  %has_ev2 = icmp ne ptr %ev2, null
  br i1 %has_ev2, label %do_close_ev, label %open_file

do_close_ev:
  call i32 @CloseHandle(ptr %ev2)
  store ptr null, ptr @prof_stop_event, align 8
  br label %open_file

open_file:
  %path = load ptr, ptr @prof_out_path, align 8
  %fp = call ptr @fopen(ptr %path, ptr @mode_wb)
  %fp_ok = icmp ne ptr %fp, null
  br i1 %fp_ok, label %write_hdr, label %cleanup

write_hdr:
  call i64 @fwrite(ptr @magic, i64 1, i64 4, ptr %fp)
  call void @carrot_rt_cpu_prof_w32(ptr %fp, i32 1)
  call void @carrot_rt_cpu_prof_w32(ptr %fp, i32 3)
  %freq = load i32, ptr @prof_freq, align 4
  call void @carrot_rt_cpu_prof_w32(ptr %fp, i32 %freq)
  %raw_cnt = load atomic i64, ptr @prof_count acquire, align 8
  %capped = icmp ugt i64 %raw_cnt, 65536
  %cnt = select i1 %capped, i64 65536, i64 %raw_cnt
  call void @carrot_rt_cpu_prof_w64(ptr %fp, i64 %cnt)
  %buf = load ptr, ptr @prof_buf, align 8
  %self_base = load i64, ptr @prof_self_base, align 8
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
  call void @carrot_rt_cpu_prof_w64(ptr %fp, i64 %tid)
  call void @carrot_rt_cpu_prof_w32(ptr %fp, i32 %depth32)
  br label %frame_loop

frame_loop:
  %j = phi i64 [ 0, %sample_body ], [ %j_next, %frame_next ]
  %fmore = icmp ult i64 %j, %depth64
  br i1 %fmore, label %frame_body, label %sample_next

frame_body:
  %fidx = add i64 %j, 2
  %pc_p = getelementptr i64, ptr %slot, i64 %fidx
  %pc = load i64, ptr %pc_p, align 8
  call void @carrot_rt_cpu_prof_w64(ptr %fp, i64 %pc)
  ; Use pc - 1 for return addresses (j > 0) so call-site symbolization stays inside the caller.
  %is_leaf_frame = icmp eq i64 %j, 0
  %pc_m1 = sub i64 %pc, 1
  %sym_pc = select i1 %is_leaf_frame, i64 %pc, i64 %pc_m1
  store i64 0, ptr %img_base, align 8
  %rf = call ptr @RtlLookupFunctionEntry(i64 %sym_pc, ptr %img_base, ptr null)
  %has_rf = icmp ne ptr %rf, null
  br i1 %has_rf, label %check_rf_mod, label %check_leaf_mod

check_rf_mod:
  %base = load i64, ptr %img_base, align 8
  %in_self = icmp eq i64 %base, %self_base
  br i1 %in_self, label %lookup_rf_sym, label %write_nosym

lookup_rf_sym:
  %begin_rva32 = load i32, ptr %rf, align 4
  %begin_rva = zext i32 %begin_rva32 to i64
  %fn_start = add i64 %base, %begin_rva
  %pc_ptr = inttoptr i64 %sym_pc to ptr
  %fi_rf = call ptr @carrot_rt_frame_info(ptr %pc_ptr)
  %has_fi_rf = icmp ne ptr %fi_rf, null
  br i1 %has_fi_rf, label %verify_rf_sym, label %write_nosym

verify_rf_sym:
  %cand_addr = load i64, ptr %fi_rf, align 8
  ; Accept only if the frame table entry lies inside this exact RUNTIME_FUNCTION.
  %exact_fn = icmp uge i64 %cand_addr, %fn_start
  br i1 %exact_fn, label %write_sym, label %write_nosym

check_leaf_mod:
  %above_base = icmp uge i64 %sym_pc, %self_base
  %rel_off = sub i64 %sym_pc, %self_base
  %in_range = icmp ult i64 %rel_off, 67108864
  %maybe_self = and i1 %above_base, %in_range
  br i1 %maybe_self, label %lookup_leaf_sym, label %write_nosym

lookup_leaf_sym:
  %lpc_ptr = inttoptr i64 %sym_pc to ptr
  %fi_leaf = call ptr @carrot_rt_frame_info(ptr %lpc_ptr)
  %has_fi_leaf = icmp ne ptr %fi_leaf, null
  br i1 %has_fi_leaf, label %verify_leaf_sym, label %write_nosym

verify_leaf_sym:
  %laddr = load i64, ptr %fi_leaf, align 8
  %ldiff = sub i64 %sym_pc, %laddr
  %lclose = icmp ult i64 %ldiff, 1048576
  br i1 %lclose, label %write_sym, label %write_nosym

write_sym:
  %fi = phi ptr [ %fi_rf, %verify_rf_sym ], [ %fi_leaf, %verify_leaf_sym ]
  call void @carrot_rt_cpu_prof_w8(ptr %fp, i8 1)
  %sym_addr = load i64, ptr %fi, align 8
  %name_pp = getelementptr i8, ptr %fi, i64 8
  %name_p = load ptr, ptr %name_pp, align 8
  %nlen_p = getelementptr i8, ptr %fi, i64 16
  %nlen64 = load i64, ptr %nlen_p, align 8
  %nlen32 = trunc i64 %nlen64 to i32
  call void @carrot_rt_cpu_prof_w32(ptr %fp, i32 %nlen32)
  call i64 @fwrite(ptr %name_p, i64 1, i64 %nlen64, ptr %fp)

  %file_pp = getelementptr i8, ptr %fi, i64 24
  %file_p = load ptr, ptr %file_pp, align 8
  %flen_p = getelementptr i8, ptr %fi, i64 32
  %flen64 = load i64, ptr %flen_p, align 8
  %flen32 = trunc i64 %flen64 to i32
  call void @carrot_rt_cpu_prof_w32(ptr %fp, i32 %flen32)
  %has_file = icmp ne i64 %flen64, 0
  br i1 %has_file, label %wfile, label %after_file

wfile:
  call i64 @fwrite(ptr %file_p, i64 1, i64 %flen64, ptr %fp)
  br label %after_file

after_file:
  %line_p = getelementptr i8, ptr %fi, i64 40
  %line = load i32, ptr %line_p, align 4
  call void @carrot_rt_cpu_prof_w32(ptr %fp, i32 %line)
  %stop_p = getelementptr i8, ptr %fi, i64 44
  %stop = load i8, ptr %stop_p, align 1
  call void @carrot_rt_cpu_prof_w8(ptr %fp, i8 %stop)
  call void @carrot_rt_cpu_prof_w64(ptr %fp, i64 %sym_addr)
  br label %frame_next

write_nosym:
  call void @carrot_rt_cpu_prof_w8(ptr %fp, i8 0)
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
