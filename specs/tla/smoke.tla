------------------------------ MODULE smoke ------------------------------
EXTENDS Naturals
CONSTANT Limit
VARIABLE value
Init == value = 1
Next == /\ value < Limit
        /\ value' = value + 1
Spec == Init /\ [][Next]_value
Bounded == value <= Limit
=============================================================================
