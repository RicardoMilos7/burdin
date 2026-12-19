typedef __SIZE_TYPE__ Size;
void *memcpy(void *,const void *,Size);
void *memmove(void *,const void *,Size);
void *memset(void *,int,Size);
__attribute__((export_name("run"))) void run(unsigned op, void *a, void *b, unsigned n, unsigned iters) {
    for (unsigned i=0;i<iters;i++) {
        switch(op) {
        case 0: memcpy(a,b,n); break;
        case 1: memmove(a,b,n); break;
        case 2: memset(a,(int)i,n); break;
        }
    }
}
