#!/usr/bin/env bash
# What the shell doctor says of the module that serves /dev/kvm. The node judges the same at its
# start: a host that fails here gets no node.

# check_pvm ROOT INSTALLED: ROOT is where /sys and /proc are found (empty for this host's own),
# INSTALLED is 1 where the running kernel has kvm_pvm, loaded or not. A modprobe of kvm_pvm says
# nothing: with a vendor module loaded it answers 0 and loads nothing.
check_pvm() {
    local at=$1 installed=$2 module vendor="" lacks="" meltdown
    local modules=${at}/sys/module
    for module in kvm_intel kvm_amd; do
        [ ! -d "${modules}/${module}" ] || vendor+=${vendor:+,}${module}
    done
    meltdown=$(cat "${at}/sys/devices/system/cpu/vulnerabilities/meltdown" 2> /dev/null || echo unknown)
    if [ -d "${modules}/kvm_pvm" ]; then
        if [ -n "${vendor}" ]; then
            record FAIL kvm-pvm "kvm_pvm and ${vendor} are both loaded, and nothing says which one serves /dev/kvm: blacklist ${vendor} in modprobe.d and start the host again"
            return
        fi
        record PASS kvm-pvm "kvm_pvm alone serves /dev/kvm: a node here is a PVM node, and its guests need a kernel built for PVM (meltdown: ${meltdown})"
        case "${meltdown}" in
            Vulnerable*) record WARN meltdown "Meltdown affects this CPU, and a PVM host runs without its mitigation: only for tenants that accept it" ;;
        esac
    elif [ -n "${vendor}" ]; then
        if [ "${installed}" = 1 ]; then
            record WARN kvm-pvm "this kernel has kvm_pvm, and ${vendor} serves /dev/kvm: a node here is a hardware node; for a PVM node run scripts/pvm-host.sh install"
        else
            record PASS kvm-pvm "${vendor} serves /dev/kvm: a node here is a hardware node (meltdown: ${meltdown})"
        fi
    elif [ "${installed}" = 1 ]; then
        grep -qwF nokaslr "${at}/proc/cmdline" 2> /dev/null || lacks=nokaslr
        # A kernel that isolates no page tables keeps kvm_pvm out for no Meltdown argument.
        [ "${meltdown}" != "Mitigation: PTI" ] \
            || lacks+="${lacks:+ and }pti=off (only where the tenants accept a host open to Meltdown)"
        record FAIL kvm-pvm "this kernel has kvm_pvm, and no KVM module is loaded${lacks:+: the boot arguments lack ${lacks}}"
    elif [ -d "${modules}/kvm" ]; then
        record PASS kvm-pvm "KVM's core module is loaded alone, as on arm64 (meltdown: ${meltdown})"
    fi
}
