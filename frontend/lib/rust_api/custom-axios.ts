import { useAuthStore } from '@/src/store/useAuthStore';
import Axios from 'axios';
import type { AxiosRequestConfig } from 'axios';
import { encodeSnapshotPath } from './snapshot-path';

export const AXIOS_INSTANCE = Axios.create({
  baseURL: '/', 
});

AXIOS_INSTANCE.interceptors.request.use((config) => {
  const token = useAuthStore.getState().token
  
  if (token) {
    config.headers.Authorization = `Bearer ${token}`
  }

  // Kios /display memakai display key read-only, bukan JWT.
  const displayKey = localStorage.getItem('display_key')
  if (!token && displayKey) {
    config.headers['X-Display-Key'] = displayKey
  }
  
  return config
})

export const customAxios = <T>(
  config: AxiosRequestConfig,
  options?: AxiosRequestConfig
): Promise<T> => {
  const source = Axios.CancelToken.source();
  const requestConfig: AxiosRequestConfig = {
    ...config,
    ...options,
    cancelToken: source.token,
  };
  if (typeof requestConfig.url === 'string') {
    requestConfig.url = encodeSnapshotPath(requestConfig.url);
  }
  const promise = AXIOS_INSTANCE({
    ...requestConfig,
  }).then(({ data }) => data);

  // @ts-expect-error cancel attached by Orval
  promise.cancel = () => {
    source.cancel('Query was cancelled');
  };

  return promise;
};
