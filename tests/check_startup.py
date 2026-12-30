"""Sample startup PSS separately, including transient image decode memory."""
import os
from measure import record

if __name__ == '__main__':
    print(record(int(os.environ['ZURA_PID']), 3, .01)['sampled_max_mib'])
