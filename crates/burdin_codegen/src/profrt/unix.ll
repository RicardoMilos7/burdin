; Burdin CPU sampling profiler runtime for Unix (Linux + macOS).
; Linked only when building for `burdin profile` (`spec/profile.md`, PF3).

declare ptr @getenv(ptr)
declare i32 @atoi(ptr)
declare i32 @strcmp(ptr, ptr)
declare ptr @calloc(i64, i64)
declare void @free(ptr)
declare ptr @fopen(ptr, ptr)
declare i64 @fwrite(ptr, i64, i64, ptr)
declare i32 @fclose(ptr)
declare i32 @sigaction(i32, ptr, ptr)
declare i32 @setitimer(i32, ptr, ptr)
declare i64 @pthread_self()
declare i32 @getpid()
declare i64 @syscall(i64, ...)
declare i32 @fcntl(i32, i32, ...)
declare i32 @ioctl(i32, i64, ...)
declare i32 @close(i32)
declare ptr @mmap(ptr, i64, i32, i32, i32, i64)
declare i32 @munmap(ptr, i64)
declare ptr @llvm.frameaddress.p0(i32)
declare ptr @burdin_rt_frame_info(ptr)

@env_out = private unnamed_addr constant [23 x i8] c"BURDIN_CPU_PROFILE_OUT\00"
@env_freq = private unnamed_addr constant [24 x i8] c"BURDIN_CPU_PROFILE_FREQ\00"
@env_backend = private unnamed_addr constant [23 x i8] c"BURDIN_PROFILE_BACKEND\00"
@str_sigprof = private unnamed_addr constant [8 x i8] c"sigprof\00"
@mode_wb = private unnamed_addr constant [3 x i8] c"wb\00"
@magic = private unnamed_addr constant [4 x i8] c"BPRF"

@prof_active = internal global i32 0, align 4
@prof_backend = internal global i32 0, align 4
@prof_freq = internal global i32 999, align 4
@prof_fd = internal global i32 -1, align 4
@prof_ring = internal global ptr null, align 8
@prof_count = internal global i64 0, align 8
@prof_buf = internal global ptr null, align 8
@prof_out_path = internal global ptr null, align 8

; Helper: write an i8 / i32 / i64 to FILE*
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

; SIGPROF handler: async-signal-safe frame-pointer stack walker.
define internal void @burdin_rt_cpu_prof_sig(i32 %sig, ptr %info, ptr %uctx) {
entry:
  %act = load atomic i32, ptr @prof_active acquire, align 4
  %on = icmp ne i32 %act, 0
  br i1 %on, label %claim, label %done

claim:
  %buf = load ptr, ptr @prof_buf, align 8
  %has_buf = icmp ne ptr %buf, null
  br i1 %has_buf, label %inc, label %done

inc:
  %idx = atomicrmw add ptr @prof_count, i64 1 monotonic, align 8
  %ok = icmp ult i64 %idx, 32768
  br i1 %ok, label %record, label %refresh

record:
  ; Each slot is 66 * i64 = 528 bytes: [tid, depth, pc[0..64]]
  %off = mul i64 %idx, 66
  %slot = getelementptr i64, ptr %buf, i64 %off
  %tid = call i64 @pthread_self()
  store i64 %tid, ptr %slot, align 8
  %depth_ptr = getelementptr i64, ptr %slot, i64 1
  store i64 0, ptr %depth_ptr, align 8

  %uc_ok = icmp ne ptr %uctx, null
  br i1 %uc_ok, label %check_mctx, label %from_fa

check_mctx:
  %has_ind = icmp ne i32 @MCTX_OFF@, 0
  br i1 %has_ind, label %load_mctx, label %from_uctx

load_mctx:
  %mctx_pp = getelementptr i8, ptr %uctx, i64 @MCTX_OFF@
  %mctx_p = load ptr, ptr %mctx_pp, align 8
  %mctx_ok = icmp ne ptr %mctx_p, null
  br i1 %mctx_ok, label %from_uctx, label %from_fa

from_uctx:
  %base_ctx = phi ptr [ %uctx, %check_mctx ], [ %mctx_p, %load_mctx ]
  %pc_p = getelementptr i8, ptr %base_ctx, i64 @PC_OFF@
  %pc0 = load i64, ptr %pc_p, align 8
  %fp_p = getelementptr i8, ptr %base_ctx, i64 @FP_OFF@
  %fp0 = load i64, ptr %fp_p, align 8
  %slot_pc0 = getelementptr i64, ptr %slot, i64 2
  store i64 %pc0, ptr %slot_pc0, align 8
  br label %walk_head

from_fa:
  %fa_ptr = call ptr @llvm.frameaddress.p0(i32 0)
  %fa0 = ptrtoint ptr %fa_ptr to i64
  br label %walk_head

walk_head:
  %fp_init = phi i64 [ %fp0, %from_uctx ], [ %fa0, %from_fa ]
  %d_init = phi i64 [ 1, %from_uctx ], [ 0, %from_fa ]
  br label %walk

walk:
  %fp = phi i64 [ %fp_init, %walk_head ], [ %next_fp, %walk_step ]
  %d = phi i64 [ %d_init, %walk_head ], [ %d_next, %walk_step ]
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
  br label %refresh

walk_done:
  store i64 %d, ptr %depth_ptr, align 8
  br label %refresh

refresh:
  br label %done

done:
  ret void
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
  br i1 %buf_ok, label %install_sig, label %ret

install_sig:
  ; Install SIGPROF (27) handler with SA_SIGINFO | SA_RESTART
  %sa = alloca [@SA_SIZE@ x i8], align 8
  call void @llvm.memset.p0.i64(ptr %sa, i8 0, i64 @SA_SIZE@, i1 false)
  store ptr @burdin_rt_cpu_prof_sig, ptr %sa, align 8
  %flags_p = getelementptr i8, ptr %sa, i64 @SA_FLAGS_OFF@
  store i32 @SA_FLAGS@, ptr %flags_p, align 4
  call i32 @sigaction(i32 27, ptr %sa, ptr null)
  store atomic i32 1, ptr @prof_active release, align 4

  ; On Linux, try perf_event_open unless BURDIN_PROFILE_BACKEND=sigprof
  %is_lin = icmp ne i32 @IS_LINUX@, 0
  br i1 %is_lin, label %check_be, label %use_itimer

check_be:
  %benv = call ptr @getenv(ptr @env_backend)
  %has_be = icmp ne ptr %benv, null
  br i1 %has_be, label %cmp_be, label %try_perf

cmp_be:
  %is_sp = call i32 @strcmp(ptr %benv, ptr @str_sigprof)
  %force_sp = icmp eq i32 %is_sp, 0
  br i1 %force_sp, label %use_itimer, label %try_perf

try_perf:
  ; struct perf_event_attr (128 bytes zeroed)
  %attr = alloca [128 x i8], align 8
  call void @llvm.memset.p0.i64(ptr %attr, i8 0, i64 128, i1 false)
  ; type = PERF_TYPE_SOFTWARE (1) at offset 0
  store i32 1, ptr %attr, align 4
  ; size = 128 at offset 4
  %sz_p = getelementptr i8, ptr %attr, i64 4
  store i32 128, ptr %sz_p, align 4
  ; config = PERF_COUNT_SW_CPU_CLOCK (0) at offset 8 (already 0)
  ; sample_freq at offset 16
  %sf_p = getelementptr i8, ptr %attr, i64 16
  %freq64 = zext i32 %freq to i64
  store i64 %freq64, ptr %sf_p, align 8
  ; sample_type = PERF_SAMPLE_IP (1) at offset 24
  %st_p = getelementptr i8, ptr %attr, i64 24
  store i64 1, ptr %st_p, align 8
  ; flags at offset 40: disabled=1 (bit 0) | inherit=1 (bit 1) | freq=1 (bit 10) = 0x403 (1027)
  %fl_p = getelementptr i8, ptr %attr, i64 40
  store i64 1027, ptr %fl_p, align 8
  ; wakeup_events = 1 at offset 48
  %wk_p = getelementptr i8, ptr %attr, i64 48
  store i32 1, ptr %wk_p, align 4
  %fd64 = call i64 (i64, ...) @syscall(i64 @SYS_PERF_EVENT_OPEN@, ptr %attr, i32 0, i32 -1, i32 -1, i64 0)
  %fd = trunc i64 %fd64 to i32
  %fd_ok = icmp sge i32 %fd, 0
  br i1 %fd_ok, label %setup_perf, label %use_itimer

setup_perf:
  store i32 %fd, ptr @prof_fd, align 4
  store i32 1, ptr @prof_backend, align 4
  ; mmap 2-page perf ring buffer (PROT_READ|PROT_WRITE=3, MAP_SHARED=1) so wakeup_events triggers SIGPROF
  %ring = call ptr @mmap(ptr null, i64 8192, i32 3, i32 1, i32 %fd, i64 0)
  store ptr %ring, ptr @prof_ring, align 8
  ; F_SETFL (4) = O_RDWR (2) | O_NONBLOCK (2048) | O_ASYNC (8192) = 10242
  call i32 (i32, i32, ...) @fcntl(i32 %fd, i32 4, i32 10242)
  ; F_SETSIG (10) = SIGPROF (27)
  call i32 (i32, i32, ...) @fcntl(i32 %fd, i32 10, i32 27)
  ; F_SETOWN (8) = getpid()
  %pid = call i32 @getpid()
  call i32 (i32, i32, ...) @fcntl(i32 %fd, i32 8, i32 %pid)
  ; PERF_EVENT_IOC_RESET (0x2403 = 9219) = 0
  call i32 (i32, i64, ...) @ioctl(i32 %fd, i64 9219, i32 0)
  ; PERF_EVENT_IOC_ENABLE (0x2400 = 9216) = 0
  call i32 (i32, i64, ...) @ioctl(i32 %fd, i64 9216, i32 0)
  br label %ret

use_itimer:
  store i32 2, ptr @prof_backend, align 4
  %usec32 = udiv i32 1000000, %freq
  %usec_nz = icmp eq i32 %usec32, 0
  %usec_clamped = select i1 %usec_nz, i32 1, i32 %usec32
  %usec64 = zext i32 %usec_clamped to i64
  %itv = alloca [32 x i8], align 8
  call void @llvm.memset.p0.i64(ptr %itv, i8 0, i64 32, i1 false)
  ; it_interval.tv_usec at offset 8, it_value.tv_usec at offset 24
  %iv_u = getelementptr i8, ptr %itv, i64 8
  store i64 %usec64, ptr %iv_u, align 8
  %val_u = getelementptr i8, ptr %itv, i64 24
  store i64 %usec64, ptr %val_u, align 8
  ; ITIMER_PROF = 2
  call i32 @setitimer(i32 2, ptr %itv, ptr null)
  br label %ret

ret:
  ret void
}

define void @burdin_rt_cpu_prof_stop() {
entry:
  %prev = atomicrmw xchg ptr @prof_active, i32 0 acq_rel, align 4
  %was_on = icmp ne i32 %prev, 0
  br i1 %was_on, label %stop_timer, label %done

stop_timer:
  %be = load i32, ptr @prof_backend, align 4
  %is_perf = icmp eq i32 %be, 1
  br i1 %is_perf, label %close_perf, label %clear_itimer

close_perf:
  %pfd = load i32, ptr @prof_fd, align 4
  %pfd_ok = icmp sge i32 %pfd, 0
  br i1 %pfd_ok, label %do_close, label %open_file

do_close:
  call i32 (i32, i64, ...) @ioctl(i32 %pfd, i64 9217, i32 0)
  %r = load ptr, ptr @prof_ring, align 8
  %has_r = icmp ne ptr %r, null
  br i1 %has_r, label %unmap_r, label %close_fd

unmap_r:
  call i32 @munmap(ptr %r, i64 8192)
  store ptr null, ptr @prof_ring, align 8
  br label %close_fd

close_fd:
  call i32 @close(i32 %pfd)
  store i32 -1, ptr @prof_fd, align 4
  br label %open_file

clear_itimer:
  %zero = alloca [32 x i8], align 8
  call void @llvm.memset.p0.i64(ptr %zero, i8 0, i64 32, i1 false)
  call i32 @setitimer(i32 2, ptr %zero, ptr null)
  br label %open_file

open_file:
  %path = load ptr, ptr @prof_out_path, align 8
  %fp = call ptr @fopen(ptr %path, ptr @mode_wb)
  %fp_ok = icmp ne ptr %fp, null
  br i1 %fp_ok, label %write_hdr, label %cleanup

write_hdr:
  call i64 @fwrite(ptr @magic, i64 1, i64 4, ptr %fp)
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 1)
  call void @burdin_rt_cpu_prof_w32(ptr %fp, i32 %be)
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
  ; FrameEntry: { addr(0), name(8), name_len(16), file(24), file_len(32), line(40), stop(44) }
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

declare void @llvm.memset.p0.i64(ptr nocapture writeonly, i8, i64, i1 immarg)
