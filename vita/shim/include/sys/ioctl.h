/* SQLite includes <sys/ioctl.h> unconditionally, but VitaSDK has none. SQLite only
 * calls ioctl for F2FS atomic writes, which this build doesn't enable. */
#pragma once
int ioctl(int fd, unsigned long request, ...);
