# census: net=yes
# curl over HTTPS through the guest's proxy variables: a download whose size is printed when it
# succeeds, a header request whose status line is printed, and a fetch from PyPI under a limit of
# 20 s whose HTTP code is printed. The workload's status is the last curl's alone: an HTTP error
# still exits 0 there, and the first two steps' failures do not count.
curl -sSfL -o /tmp/page https://example.com/ && wc -c /tmp/page
curl -sSI https://www.google.com/ | head -n 1
curl -sS --max-time 20 -o /dev/null -w '%{http_code}\n' https://pypi.org/simple/requests/
