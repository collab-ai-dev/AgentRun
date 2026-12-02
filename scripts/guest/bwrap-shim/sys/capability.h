/*
 * Stands in for libcap's <sys/capability.h> when the tools drive's bubblewrap is linked: the
 * kernel's capability structures, the capget and capset calls the C library carries, and a
 * capability-name parser that refuses every name, so bubblewrap refuses every capability named
 * in --cap-add or --cap-drop (only the word ALL, which it reads itself, passes).
 */
#ifndef AGENTRUN_BWRAP_SHIM_SYS_CAPABILITY_H
#define AGENTRUN_BWRAP_SHIM_SYS_CAPABILITY_H

#include <linux/capability.h>

typedef int cap_value_t;

int capget (cap_user_header_t header, cap_user_data_t data);
int capset (cap_user_header_t header, const cap_user_data_t data);
int cap_from_name (const char *name, cap_value_t *value);

#endif
