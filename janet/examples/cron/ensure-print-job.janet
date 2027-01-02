(cron/ensure "example"
             :minute 6
             :hour 4
             :day-of-week 5
             :label "print-job"
             :user "lp"
             :command (argcat "/bin/print-thing" "arg1" "arg2" "arg3"))
