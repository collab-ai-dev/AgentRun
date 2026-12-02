/*
 * The capability-name parser of the tools drive's bubblewrap: every name is refused.
 */
#include <errno.h>
#include <sys/capability.h>

int
cap_from_name (const char *name, cap_value_t *value)
{
  (void) name;
  (void) value;
  errno = EINVAL;
  return -1;
}
