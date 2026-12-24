# aggr


Manage link aggregations

### Resource Name

aggr name [`:string`]

## aggr/ensure


### Mandatory Properties

|  key  |  type  |  description  |  default  |
|-------|--------|---------------|-----------|
| `:lacp-mode` | `string` | LACP mode. Allowed values: "off", "active", "passive". | `"off"` |
| `:lacp-timer` | `string` | LACP timer value. Allowed values: "short", "long". | `"short"` |
| `:links` | `tuple` | Underlying links. |  |
| `:policy` | `string` | Port selection policy. | `"L4"` |

### Optional Properties

|  key  |  type  |  description  |  default  |
|-------|--------|---------------|-----------|
| `:mac-address` | `string` | Unicast hardware address. |  |

## aggr/remove


### Mandatory Properties

None

### Optional Properties

None

## Notes


- Changing the underlying links forces removal and re-creation of the aggr.

- The hardware address cannot be changed on an existing aggr.

## Examples


```janet
(aggr/ensure "aggr0"
             :lacp-timer "long"
             :policy "L2,L3"
             :mac-address "2:8:20:30:a8:55"
             :links ["vioif1" "vioif2" "vioif3"])
```


```janet
(aggr/remove "aggr1")
```
