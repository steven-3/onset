#include <libproc.h>
#include <mach/mach_time.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    struct rusage_info_v4 info;
    mach_timebase_info_data_t base;
    if (argc != 2 || mach_timebase_info(&base) ||
        proc_pid_rusage(atoi(argv[1]), RUSAGE_INFO_V4, (rusage_info_t *)&info)) return 1;
    double seconds = (double)base.numer / base.denom / 1e9;
    printf("%.6f %llu %llu %.9f %llu\n", mach_absolute_time() * seconds,
           info.ri_resident_size, info.ri_phys_footprint,
           (info.ri_user_time + info.ri_system_time) * seconds, info.ri_pkg_idle_wkups);
}
