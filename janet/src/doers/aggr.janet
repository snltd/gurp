(use ./lib/definers)
(import ../collector)

(defdoer :aggr
  "Manage link aggregations"
  :name-is "aggr name"
  (ensure
    (property "links" [:tuple] :mandatory "Underlying links")
    (property "policy" [:string] :mandatory "Port selection policy"
              :default "L4")
    (property "lacp-mode" [:string] :mandatory "LACP mode"
              :values ["off" "active" "passive"]
              :default "off")
    (property "lacp-timer" [:string] :mandatory "LACP timer value"
              :values ["short" "long"]
              :default "short")
    (property "mac-address" [:string] :optional "Unicast hardware address"))

  (notes
    "Changing the underlying links forces removal and re-creation of the aggr."
    "The hardware address cannot be changed on an existing aggr."))

(make-fn :ensure "aggr")
(make-fn :remove "aggr")
